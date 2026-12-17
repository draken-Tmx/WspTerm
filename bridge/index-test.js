
import makeWASocket, {
    useMultiFileAuthState,
    DisconnectReason,
    Browsers,
    downloadMediaMessage,
    extractSyncdPatches,
    decodePatches,
    decodeSyncdSnapshot,
    newLTHashState,
    S_WHATSAPP_NET,
    proto,
    getUrlFromDirectPath,
} from "@whiskeysockets/baileys";

import qrcode from "qrcode-terminal";
import fs from "node:fs/promises";
import path from "node:path";
import readline from "node:readline";

const AUTH_DIR = "./auth-data";
const DATA_DIR = "./data";
const IS_LITE = process.env.WSPTERM_LITE === "1";
const MEDIA_DIR = path.join(DATA_DIR, "media");
const SNAPSHOT_FILE = path.join(DATA_DIR, "snapshot.json");
const STICKER_FAVORITES_FILE = path.join(DATA_DIR, "stickers.json");

const silentLogger = {
    level: "silent",
    child() { return this; },
    trace() {},
    debug() {},
    info() {},
    warn() {},
    error() {},
    fatal() {},
};

const downloadingMedia = new Set();
const announcedMedia = new Set();

const chats = new Map();
const contacts = new Map();
const messages = new Map();
const favoriteStickers = new Map();
const recentStickers = new Map();
const pendingHistoryStickers = [];

let favoritesRefreshing = false;
let recentStickersRequestedAt = 0;
let stickersListTimer = null;

let saveQueue = Promise.resolve();
let reconnectTimer = null;
let isStarting = false;
let connectedSocket = null;

function log(message) {
    process.stderr.write(`[WspTerm Sync] ${message}\n`);
}

function emit(type, data) {
    try {
        const output = JSON.stringify(
            { type, data },
            (_key, value) => {
                return typeof value === "bigint"
                    ? value.toString()
                    : value;
            }
        );

        process.stdout.write(`${output}\n`);
    } catch (error) {
        log(`Error emitiendo evento ${type}: ${error.message}`);
    }
}

function mergeItems(target, items) {
    if (!Array.isArray(items)) return;

    for (const item of items) {
        if (!item?.id) continue;

        const previous = target.get(item.id) ?? {};

        target.set(item.id, {
            ...previous,
            ...item,
        });
    }
}

function messageKey(message) {
    const key = message?.key;

    if (!key?.id) return null;

    return [
        key.remoteJid ?? "",
        key.participant ?? "",
        key.id,
    ].join(":");
}

function mergeMessages(items) {
    if (!Array.isArray(items)) return;

    for (const message of items) {
        const id = messageKey(message);

        if (!id) continue;

        const previous = messages.get(id) ?? {};

        messages.set(id, {
            ...previous,
            ...message,
            key: {
                ...previous.key,
                ...message.key,
            },
        });
    }
}

function unwrapMessage(message) {
    for (const key of [
        "ephemeralMessage",
        "viewOnceMessage",
        "viewOnceMessageV2",
        "viewOnceMessageV2Extension",
        "documentWithCaptionMessage",
        "editedMessage",
        "deviceSentMessage",
    ]) {
        const inner = message?.[key]?.message;

        if (inner) {
            return unwrapMessage(inner);
        }
    }

    return message;
}

function mediaIdFromKey(key) {
    const id = key?.id;

    if (typeof id !== "string" || !id) {
        return "";
    }

    return id.replace(/[^a-zA-Z0-9._-]/g, "_");
}

function isStickerMessage(message) {
    return Boolean(unwrapMessage(message?.message)?.stickerMessage);
}

function emitMediaReady(message, id) {
    if (IS_LITE) return;

    if (!message?.key?.id || announcedMedia.has(id)) {
        return;
    }

    announcedMedia.add(id);

    emit("media.ready", {
        id: message.key.id,
        chatId: message.key.remoteJid ?? "",
        file: `${id}.webp`,
    });
}

function stickerFileId(hash) {
    return hash.replace(/[^a-zA-Z0-9._-]/g, "_").slice(0, 48);
}

async function fileExists(target) {
    try {
        await fs.access(target);
        return true;
    } catch {
        return false;
    }
}

async function loadStickerFavorites() {
    try {
        const contents = await fs.readFile(STICKER_FAVORITES_FILE, "utf8");
        const list = JSON.parse(contents);

        if (!Array.isArray(list)) {
            return;
        }

        for (const item of list) {
            if (typeof item?.hash !== "string" || typeof item?.file !== "string") {
                continue;
            }

            if (item.kind === "recent") {
                recentStickers.set(item.hash, item);
            } else {
                favoriteStickers.set(item.hash, item);
            }
        }
    } catch (error) {
        if (error.code !== "ENOENT") {
            log(`No se pudieron cargar favoritos: ${error.message}`);
        }
    }
}

function saveStickerFavorites() {
    saveQueue = saveQueue
        .then(async () => {
            await fs.mkdir(DATA_DIR, { recursive: true });
            const temporaryFile = `${STICKER_FAVORITES_FILE}.tmp`;
            const entries = [
                ...[...favoriteStickers.values()].map(item => ({
                    ...item,
                    kind: "favorite",
                })),
                ...[...recentStickers.values()].map(item => ({
                    ...item,
                    kind: "recent",
                })),
            ];

            await fs.writeFile(
                temporaryFile,
                JSON.stringify(entries, null, 2),
                "utf8"
            );
            await fs.rename(temporaryFile, STICKER_FAVORITES_FILE);
        })
        .catch(error => {
            log(`Error guardando favoritos: ${error.message}`);
        });

    return saveQueue;
}

async function emitStickersList() {
    const entries = [];
    const seenPaths = new Set();
    const seenHashes = new Set();

    for (const favorite of favoriteStickers.values()) {
        if (seenPaths.has(favorite.file) || seenHashes.has(favorite.hash)) {
            continue;
        }

        if (!(await fileExists(path.join(MEDIA_DIR, favorite.file)))) {
            continue;
        }

        seenPaths.add(favorite.file);
        seenHashes.add(favorite.hash);
        entries.push({
            name: favorite.name,
            path: `bridge/data/media/${favorite.file}`,
            favorite: true,
            timestamp: Number(favorite.timestamp ?? 0),
        });
    }

    for (const recent of recentStickers.values()) {
        if (seenPaths.has(recent.file) || seenHashes.has(recent.hash)) {
            continue;
        }

        if (!(await fileExists(path.join(MEDIA_DIR, recent.file)))) {
            continue;
        }

        seenPaths.add(recent.file);
        seenHashes.add(recent.hash);
        entries.push({
            name: recent.name,
            path: `bridge/data/media/${recent.file}`,
            favorite: false,
            timestamp: Number(recent.timestamp ?? 0),
        });
    }

    for (const message of messages.values()) {
        const content = unwrapMessage(message?.message);
        const sticker = content?.stickerMessage;

        if (!sticker) {
            continue;
        }

        const id = mediaIdFromKey(message.key);

        if (!id) {
            continue;
        }

        const file = `${id}.webp`;

        if (seenPaths.has(file)) {
            continue;
        }

        if (!(await fileExists(path.join(MEDIA_DIR, file)))) {
            continue;
        }

        const hash = sticker.fileSha256
            ? Buffer.from(sticker.fileSha256).toString("base64")
            : "";

        if (hash && seenHashes.has(hash)) {
            continue;
        }

        seenPaths.add(file);

        if (hash) {
            seenHashes.add(hash);
        }

        const label = typeof sticker.accessibilityLabel === "string"
            ? sticker.accessibilityLabel.trim()
            : "";
        const emojis = Array.isArray(sticker.emojis)
            ? sticker.emojis.join(" ").trim()
            : "";

        entries.push({
            name: label || emojis || "Sticker",
            path: `bridge/data/media/${file}`,
            favorite: false,
            timestamp: Number(message.messageTimestamp ?? 0),
        });
    }

    entries.sort((a, b) => {
        return Number(b.favorite) - Number(a.favorite)
            || b.timestamp - a.timestamp;
    });

    emit("stickers.list", {
        stickers: entries.map(entry => ({
            name: entry.name,
            path: entry.path,
            favorite: entry.favorite,
        })),
    });
}

function scheduleStickersList() {
    if (stickersListTimer) {
        return;
    }

    stickersListTimer = setTimeout(() => {
        stickersListTimer = null;
        emitStickersList().catch(error => {
            log(`Error listando stickers: ${error.message}`);
        });
    }, 100);
}

function normalizeStickerMedia(sticker) {
    if (!sticker || typeof sticker !== "object") {
        return sticker;
    }

    if (!sticker.url && sticker.directPath) {
        return {
            ...sticker,
            url: getUrlFromDirectPath(sticker.directPath),
        };
    }

    return sticker;
}

async function downloadStickerContent(sock, sticker, id, target) {
    if (IS_LITE) return;
    if (await fileExists(target)) {
        return true;
    }

    try {
        const fake = {
            key: {
                id,
                fromMe: false,
                remoteJid: "status@broadcast",
            },
            message: {
                stickerMessage: normalizeStickerMedia(sticker),
            },
        };

        const buffer = await downloadMediaMessage(
            fake,
            "buffer",
            {},
            {
                logger: silentLogger,
                reuploadRequest: msg => sock.updateMediaMessage(msg),
            }
        );

        await fs.mkdir(MEDIA_DIR, { recursive: true });
        await fs.writeFile(target, buffer);
        return true;
    } catch (error) {
        log(`No se pudo descargar sticker ${id}: ${error.message}`);
        return false;
    }
}

function extractPdoStickerMessages(message) {
    const response =
        message?.message?.protocolMessage
            ?.peerDataOperationRequestResponseMessage;

    if (!response) {
        return [];
    }

    return (response.peerDataOperationResult ?? [])
        .map(result => result?.stickerMessage)
        .filter(Boolean);
}

async function processStickerMetadata(sock, stickers, source) {
    if (!sock || !Array.isArray(stickers) || !stickers.length) {
        return;
    }

    let changed = false;

    for (const sticker of stickers) {
        const hash = sticker?.fileSha256
            ? Buffer.from(sticker.fileSha256).toString("base64")
            : "";

        if (!hash || recentStickers.has(hash) || favoriteStickers.has(hash)) {
            continue;
        }

        const prefix = source === "favorite" ? "favh_" : "recent_";
        const id = `${prefix}${stickerFileId(hash)}`;
        const file = `${id}.webp`;

        if (!(await downloadStickerContent(sock, sticker, id, path.join(MEDIA_DIR, file)))) {
            continue;
        }

        const entry = {
            hash,
            file,
            id,
            name: source === "favorite"
                ? `Favorito ${hash.slice(0, 6)}`
                : `Reciente ${hash.slice(0, 6)}`,
            favorite: source === "favorite",
            timestamp: Date.now(),
        };

        if (source === "favorite") {
            favoriteStickers.set(hash, entry);
        } else {
            recentStickers.set(hash, entry);
        }

        changed = true;
    }

    if (changed) {
        await saveStickerFavorites();
        scheduleStickersList();
    }
}

function queueHistoryStickers(items) {
    for (const item of items) {
        if (connectedSocket) {
            processStickerMetadata(connectedSocket, [item.sticker], item.source)
                .catch(error => {
                    log(`Error con stickers de historial: ${error.message}`);
                });
        } else {
            pendingHistoryStickers.push(item);
        }
    }
}

function extractHistoryField(buffer, fieldNumber) {
    const bytes = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
    const results = [];
    let offset = 0;

    const readVarint = () => {
        let result = 0;
        let shift = 0;

        while (offset < bytes.length) {
            const byte = bytes[offset++];
            result += (byte & 0x7f) * 2 ** shift;

            if (!(byte & 0x80)) {
                return result;
            }

            shift += 7;

            if (shift > 56) {
                throw new Error("varint demasiado largo");
            }
        }

        throw new Error("fin de buffer inesperado");
    };

    while (offset < bytes.length) {
        const key = readVarint();
        const field = Math.floor(key / 8);
        const wire = key % 8;

        if (wire === 0) {
            readVarint();
        } else if (wire === 1) {
            offset += 8;
        } else if (wire === 2) {
            const length = readVarint();
            const end = offset + length;

            if (end > bytes.length) {
                throw new Error("longitud inválida");
            }

            if (field === fieldNumber) {
                results.push(bytes.subarray(offset, end));
            }

            offset = end;
        } else if (wire === 5) {
            offset += 4;
        } else {
            break;
        }
    }

    return results;
}

function installHistoryStickerCapture() {
    const originalDecode = proto.HistorySync.decode;

    proto.HistorySync.decode = function (buffer, length) {
        const favorites = [];

        try {
            for (const slice of extractHistoryField(buffer, 22)) {
                favorites.push(proto.StickerMetadata.decode(slice));
            }
        } catch {}

        const result = originalDecode.call(this, buffer, length);
        const items = [];

        for (const sticker of result.recentStickers ?? []) {
            items.push({ source: "recent", sticker });
        }

        for (const sticker of favorites) {
            items.push({ source: "favorite", sticker });
        }

        if (items.length) {
            queueHistoryStickers(items);
        }

        return result;
    };
}

async function processRecentStickerBootstrap(sock, message) {
    const stickers = extractPdoStickerMessages(message);

    if (!stickers.length) {
        return;
    }

    await processStickerMetadata(sock, stickers, "recent");
    log(`Stickers recientes de WhatsApp: ${recentStickers.size}`);
}

async function requestRecentStickers(sock) {
    if (!sock) {
        return;
    }

    const now = Date.now();

    if (now - recentStickersRequestedAt < 30_000) {
        return;
    }

    recentStickersRequestedAt = now;

    try {
        await sock.sendPeerDataOperationMessage({
            peerDataOperationRequestType:
                proto.Message.PeerDataOperationRequestType
                    .SEND_RECENT_STICKER_BOOTSTRAP,
        });
        log("Solicitando stickers recientes al teléfono...");
    } catch (error) {
        log(`No se pudieron pedir stickers recientes: ${error.message}`);
    }
}

async function refreshFavoriteStickers(sock) {
    if (IS_LITE) return;
    if (!sock || favoritesRefreshing) {
        return;
    }

    favoritesRefreshing = true;

    try {
        const collections = ["regular_low", "regular_high", "regular"];
        const result = await sock.query({
            tag: "iq",
            attrs: {
                to: S_WHATSAPP_NET,
                xmlns: "w:sync:app:state",
                type: "set",
            },
            content: [{
                tag: "sync",
                attrs: {},
                content: collections.map(name => ({
                    tag: "collection",
                    attrs: {
                        name,
                        version: "0",
                        return_snapshot: "true",
                    },
                })),
            }],
        });

        const decoded = await extractSyncdPatches(result, {});
        const mutations = [];

        for (const [name, collection] of Object.entries(decoded)) {
            const getKey = async keyId => {
                const keys = await sock.authState.keys.get(
                    "app-state-sync-key",
                    [keyId]
                );
                return keys[keyId];
            };

            if (collection.snapshot) {
                try {
                    const { mutationMap } = await decodeSyncdSnapshot(
                        name,
                        collection.snapshot,
                        getKey,
                        undefined,
                        false,
                        silentLogger
                    );
                    mutations.push(...Object.values(mutationMap));
                } catch (error) {
                    log(`Snapshot app state ${name}: ${error.message}`);
                }
            }

            if (collection.patches?.length) {
                try {
                    const { mutationMap } = await decodePatches(
                        name,
                        collection.patches,
                        newLTHashState(),
                        getKey,
                        {},
                        undefined,
                        silentLogger,
                        false
                    );
                    mutations.push(...Object.values(mutationMap));
                } catch (error) {
                    log(`Parches app state ${name}: ${error.message}`);
                }
            }
        }

        let changed = false;

        for (const mutation of mutations) {
            const action = mutation?.syncAction?.value?.stickerAction;

            if (!action) {
                continue;
            }

            const index = Array.isArray(mutation.index) ? mutation.index : [];

            if (String(index[0]) !== "favoriteSticker") {
                continue;
            }

            const hash = typeof index[1] === "string" ? index[1] : "";

            if (!hash) {
                continue;
            }

            if (action.isFavorite === false) {
                if (favoriteStickers.delete(hash)) {
                    changed = true;
                }
                continue;
            }

            if (action.isFavorite !== true) {
                continue;
            }

            const file = `fav_${stickerFileId(hash)}.webp`;
            const target = path.join(MEDIA_DIR, file);
            const existing = favoriteStickers.get(hash);

            if (!(await fileExists(target))) {
                try {
                    const fake = {
                        key: {
                            id: `fav_${stickerFileId(hash)}`,
                            fromMe: false,
                            remoteJid: "status@broadcast",
                        },
                        message: { stickerMessage: action },
                    };

                    const buffer = await downloadMediaMessage(
                        fake,
                        "buffer",
                        {},
                        {
                            logger: silentLogger,
                            reuploadRequest: msg => sock.updateMediaMessage(msg),
                        }
                    );

                    await fs.mkdir(MEDIA_DIR, { recursive: true });
                    await fs.writeFile(target, buffer);
                } catch (error) {
                    log(
                        `No se pudo descargar favorito `
                        + `${hash.slice(0, 8)}: ${error.message}`
                    );
                    continue;
                }
            }

            if (!existing || existing.file !== file) {
                favoriteStickers.set(hash, {
                    hash,
                    file,
                    id: `fav_${stickerFileId(hash)}`,
                    name: `Favorito ${hash.slice(0, 6)}`,
                    timestamp: Date.now(),
                });
                changed = true;
            }
        }

        if (changed) {
            await saveStickerFavorites();
            scheduleStickersList();
        }
    } catch (error) {
        log(`No se pudieron leer stickers favoritos: ${error.message}`);
    } finally {
        favoritesRefreshing = false;
    }

}

async function saveStickerMedia(sock, message) {
    if (IS_LITE) return; 
    const sticker = normalizeStickerMedia(
        unwrapMessage(message?.message)?.stickerMessage
    );

    if (!sticker) {
        return;
    }

    const id = mediaIdFromKey(message.key);

    if (!id) {
        return;
    }

    const target = path.join(MEDIA_DIR, `${id}.webp`);

    if (await fileExists(target)) {
        emitMediaReady(message, id);
        return;
    }

    if (downloadingMedia.has(id)) {
        return;
    }

    downloadingMedia.add(id);

    try {
        await fs.mkdir(MEDIA_DIR, { recursive: true });

        const buffer = await downloadMediaMessage(
            {
                key: message.key,
                message: { stickerMessage: sticker },
            },
            "buffer",
            {},
            {
                logger: silentLogger,
                reuploadRequest: msg => sock.updateMediaMessage(msg),
            }
        );

        await fs.writeFile(target, buffer);
        emitMediaReady(message, id);
        scheduleStickersList();
        log(`Sticker guardado: ${id}`);
    } catch (error) {
        log(`No se pudo descargar sticker ${id}: ${error.message}`);
    } finally {
        downloadingMedia.delete(id);
    }
}

function processStickers(sock, items) {
    if (!Array.isArray(items)) {
        return;
    }

    for (const message of items) {
        if (!isStickerMessage(message)) {
            continue;
        }

        saveStickerMedia(sock, message).catch(error => {
            log(`Error procesando sticker: ${error.message}`);
        });
    }
}

function updateMessages(items) {
    if (!Array.isArray(items)) return;

    for (const item of items) {
        const id = messageKey(item);

        if (!id) continue;

        const previous = messages.get(id) ?? {};

        messages.set(id, {
            ...previous,
            ...item.update,
            key: {
                ...previous.key,
                ...item.key,
            },
        });
    }
}

async function loadSnapshot() {
    try {
        const contents = await fs.readFile(
            SNAPSHOT_FILE,
            "utf8"
        );

        const snapshot = JSON.parse(contents);

        mergeItems(chats, snapshot.chats);
        mergeItems(contacts, snapshot.contacts);
        mergeMessages(snapshot.messages);

        for (const chat of snapshot.chats ?? []) {
            mergeMessages(chat.messages);
        }

        log(
            `Snapshot cargado: ${chats.size} chats, `
            + `${contacts.size} contactos, `
            + `${messages.size} mensajes.`
        );
    } catch (error) {
        if (error.code === "ENOENT") {
            log("No existe snapshot anterior. Se creará uno nuevo.");
            return;
        }

        throw error;
    }
}

function saveSnapshot() {
    saveQueue = saveQueue
        .then(async () => {
            await fs.mkdir(DATA_DIR, { recursive: true });

            const cleanChats = [...chats.values()].map(chat => {
                const { messages: _oldMessages, ...data } = chat;
                return data;
            });

            const snapshot = {
                chats: cleanChats,
                contacts: [...contacts.values()],
                messages: [...messages.values()],
                updatedAt: new Date().toISOString(),
            };

            const temporaryFile = `${SNAPSHOT_FILE}.tmp`;

            await fs.writeFile(
                temporaryFile,
                JSON.stringify(snapshot, null, 2),
                "utf8"
            );

            await fs.rename(temporaryFile, SNAPSHOT_FILE);

            log(
                `Guardado: ${snapshot.chats.length} chats, `
                + `${snapshot.contacts.length} contactos, `
                + `${snapshot.messages.length} mensajes.`
            );
        })
        .catch(error => {
            log(`Error guardando datos: ${error.message}`);
        });

    return saveQueue;
}

function emitSnapshot() {
    emit("history", {
        chats: [...chats.values()],
        contacts: [...contacts.values()],
        messages: [...messages.values()],
    });
}

function printHistoryDiagnostics(history) {
    log("========== HISTORIAL ==========");
    log(`Chats recibidos: ${history.chats?.length ?? 0}`);
    log(`Contactos recibidos: ${history.contacts?.length ?? 0}`);
    log(`Mensajes recibidos: ${history.messages?.length ?? 0}`);
    log(`isLatest: ${history.isLatest ?? false}`);
    log(`Progress: ${history.progress ?? "sin dato"}`);
    log(`Sync type: ${history.syncType ?? "sin dato"}`);
    log("===============================");
}

async function handleDeleteChat(command) {
    const chatId = command.data?.chatId;

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("delete.result", {
            ok: false,
            error: "Chat inválido.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("delete.result", {
            ok: false,
            chatId,
            error: "WhatsApp todavía no está conectado.",
        });
        return;
    }

    try {
        let lastMessages = [];

        for (const message of messages.values()) {
            if (message?.key?.remoteJid !== chatId) {
                continue;
            }

            if (!message.key.id || !message.messageTimestamp) {
                continue;
            }

            if (
                !lastMessages.length
                || Number(message.messageTimestamp)
                    > Number(lastMessages[0].messageTimestamp)
            ) {
                lastMessages = [message];
            }
        }

        await connectedSocket.chatModify(
            {
                delete: true,
                lastMessages,
            },
            chatId
        );

        chats.delete(chatId);

        for (const [key, message] of messages) {
            if (message?.key?.remoteJid === chatId) {
                messages.delete(key);
            }
        }

        await saveSnapshot();

        emit("delete.result", {
            ok: true,
            chatId,
        });

        log(`Chat eliminado: ${chatId}.`);
    } catch (error) {
        log(`Error eliminando chat ${chatId}: ${error.message}`);

        emit("delete.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function handleSendSticker(command) {
    const chatId = command.data?.chatId;
    const encoded = command.data?.data;

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("send.result", {
            ok: false,
            error: "Chat inválido.",
        });
        return;
    }

    if (typeof encoded !== "string" || !encoded.trim()) {
        emit("send.result", {
            ok: false,
            error: "Sticker inválido.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("send.result", {
            ok: false,
            error: "WhatsApp todavía no está conectado.",
        });
        return;
    }

    try {
        const buffer = Buffer.from(encoded, "base64");

        if (!buffer.length) {
            throw new Error("El sticker está vacío.");
        }

        const sentMessage = await connectedSocket.sendMessage(
            chatId,
            { sticker: buffer }
        );

        if (!sentMessage) {
            throw new Error("Baileys no devolvió el mensaje enviado.");
        }

        mergeMessages([sentMessage]);

        const id = mediaIdFromKey(sentMessage.key);

        if (id) {
            await fs.mkdir(MEDIA_DIR, { recursive: true });
            await fs.writeFile(path.join(MEDIA_DIR, `${id}.webp`), buffer);
            emitMediaReady(sentMessage, id);
            scheduleStickersList();
        }

        await saveSnapshot();

        emit("send.result", {
            ok: true,
            chatId,
            message: sentMessage,
        });

        log(`Sticker enviado a ${chatId}.`);
    } catch (error) {
        log(`Error enviando sticker: ${error.message}`);

        emit("send.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function handleCommand(command) {
    if (command?.type === "deleteChat") {
        await handleDeleteChat(command);
        return;
    }

    if (command?.type === "sendSticker") {
        await handleSendSticker(command);
        return;
    }

    if (command?.type === "stickers.request") {
      if (IS_LITE) return;

      emitStickersList().catch(error => {
          log(`Error listando stickers: ${error.message}`);
      });

      refreshFavoriteStickers(connectedSocket)
          .then(() => emitStickersList())
          .catch(error => {
              log(`Error actualizando favoritos: ${error.message}`);
          });
    }

    if (command?.type !== "send") {
        return;
    }

    const chatId = command.data?.chatId;
    const text = command.data?.text;

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("send.result", {
            ok: false,
            error: "Chat inválido.",
        });
        return;
    }

    if (typeof text !== "string" || !text.trim()) {
        emit("send.result", {
            ok: false,
            error: "El mensaje está vacío.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("send.result", {
            ok: false,
            error: "WhatsApp todavía no está conectado.",
        });
        return;
    }

    try {
        const sentMessage = await connectedSocket.sendMessage(
            chatId,
            { text: text.trim() }
        );

        if (!sentMessage) {
            throw new Error("Baileys no devolvió el mensaje enviado.");
        }

        mergeMessages([sentMessage]);

        await saveSnapshot();

        emit("send.result", {
            ok: true,
            chatId,
            message: sentMessage,
        });

        log(`Mensaje enviado a ${chatId}.`);
    } catch (error) {
        log(`Error enviando mensaje: ${error.message}`);

        emit("send.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

const commandInput = readline.createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
});

commandInput.on("line", line => {
    if (!line.trim()) return;

    let command;

    try {
        command = JSON.parse(line);
    } catch {
        log("Se recibió un comando JSON inválido.");
        return;
    }

    handleCommand(command).catch(error => {
        log(`Error procesando comando: ${error.message}`);

        emit("send.result", {
            ok: false,
            error: error.message,
        });
    });
});

async function start() {
    if (isStarting) return;

    isStarting = true;

    try {
        const { state, saveCreds } =
            await useMultiFileAuthState(AUTH_DIR);

        const sock = makeWASocket({
            auth: state,
            browser: Browsers.macOS("Chrome"),

            syncFullHistory: true,
            fireInitQueries: true,
            markOnlineOnConnect: false,
            printQRInTerminal: false,

            shouldSyncHistoryMessage: () => true,

            logger: silentLogger,
        });

        sock.ev.on("creds.update", saveCreds);

        sock.ev.on("messaging-history.status", status => {
            log("ESTADO DE SINCRONIZACIÓN:");
            log(`Tipo: ${status.syncType ?? "sin dato"}`);
            log(`Estado: ${status.status ?? "sin dato"}`);
            log(`Explícito: ${status.explicit ?? "sin dato"}`);
        });

        sock.ev.on("messaging-history.set", async history => {
            printHistoryDiagnostics(history);

            mergeItems(chats, history.chats);
            mergeItems(contacts, history.contacts);
            mergeMessages(history.messages);

            log(`Mensajes únicos acumulados: ${messages.size}`);

            emitSnapshot();
            await saveSnapshot();
            processStickers(sock, history.messages ?? []);
        });

        sock.ev.on("connection.update", ({
            connection,
            qr,
            lastDisconnect,
        }) => {
            if (qr) {
                log("QR generado. Esperando vinculación...");

                qrcode.generate(qr, { small: true }, code => {
                    emit("qr", { code });
                });
            }

            if (connection === "open") {
                connectedSocket = sock;

                log("WhatsApp conectado.");

                emit("connection", {
                    status: "connected",
                });

                processStickers(sock, [...messages.values()]);

                refreshFavoriteStickers(sock)
                    .then(() => scheduleStickersList())
                    .catch(error => {
                        log(`Error actualizando favoritos: ${error.message}`);
                    });

                requestRecentStickers(sock);

                for (const item of pendingHistoryStickers.splice(0)) {
                    processStickerMetadata(sock, [item.sticker], item.source)
                        .catch(error => {
                            log(`Error con stickers de historial: ${error.message}`);
                        });
                }
            }

            if (connection === "close") {
                if (connectedSocket === sock) {
                    connectedSocket = null;
                }

                const code =
                    lastDisconnect?.error?.output?.statusCode;

                log(`Conexión cerrada: ${code ?? "desconocido"}`);

                emit("connection", {
                    status: "disconnected",
                    code: code ?? null,
                });

                if (code === DisconnectReason.loggedOut) {
                    log("Sesión cerrada. No se reconectará.");
                    return;
                }

                if (reconnectTimer) {
                    clearTimeout(reconnectTimer);
                }

                log("Reconectando en 3 segundos...");

                reconnectTimer = setTimeout(() => {
                    isStarting = false;

                    start().catch(error => {
                        log(`Error al reconectar: ${error.message}`);
                    });
                }, 3000);
            }
        });

        sock.ev.on("messages.upsert", async event => {
            const received = event.messages ?? [];

            mergeMessages(received);

            log(
                `Mensajes nuevos: ${received.length} `
                + `(tipo: ${event.type ?? "desconocido"})`
            );

            log(`Mensajes únicos acumulados: ${messages.size}`);

            emit("messages.upsert", {
                messages: received,
                type: event.type ?? "unknown",
            });

            for (const message of received) {
                processRecentStickerBootstrap(sock, message).catch(error => {
                    log(`Error procesando stickers recientes: ${error.message}`);
                });
            }

            await saveSnapshot();
            processStickers(sock, received);
        });

        sock.ev.on("messages.update", async updates => {
            updateMessages(updates);

            emit("messages.update", updates);

            await saveSnapshot();
        });

        sock.ev.on("chats.upsert", async items => {
            mergeItems(chats, items);
            emit("chats.upsert", items);
            await saveSnapshot();
        });

        sock.ev.on("chats.update", async items => {
            mergeItems(chats, items);
            emit("chats.update", items);
            await saveSnapshot();
        });

        sock.ev.on("contacts.upsert", async items => {
            mergeItems(contacts, items);
            emit("contacts.upsert", items);
            await saveSnapshot();
        });

        sock.ev.on("contacts.update", async items => {
            mergeItems(contacts, items);
            emit("contacts.update", items);
            await saveSnapshot();
        });

    } finally {
        isStarting = false;
    }
}

installHistoryStickerCapture();

await loadSnapshot();
await loadStickerFavorites();

emitSnapshot();

start().catch(error => {
    log(`Error fatal: ${error.stack ?? error}`);
    process.exit(1);
});

