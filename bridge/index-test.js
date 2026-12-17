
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
    ALL_WA_PATCH_NAMES,
} from "@whiskeysockets/baileys";

import qrcode from "qrcode-terminal";
import fsSync from "node:fs";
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
const mediaQueue = [];
const queuedMedia = new Set();
let activeMediaDownloads = 0;

const chats = new Map();
const contacts = new Map();
const messages = new Map();
const messageIndex = new Map();
const favoriteStickers = new Map();
const recentStickers = new Map();
const pendingHistoryStickers = [];

let favoritesRefreshing = false;
let favoritesRefreshedAt = 0;
let recentStickersRequestedAt = 0;
let stickersListTimer = null;

let saveQueue = Promise.resolve();
let reconnectTimer = null;
let isStarting = false;
let connectedSocket = null;
let activeChatId = null;
let syncSettleTimer = null;
let syncInterval = null;
let initialSyncTimer = null;
let historyFlushTimer = null;
let appendFlushTimer = null;
let initialSyncComplete = false;
let pendingAppendMessages = [];
let backfillActive = false;
let backfillJobs = [];
let backfillInFlight = new Map();
let backfillPending = 0;
let backfillDone = 0;
let backfillTotal = 0;
let backfillStartedAt = 0;
const SYNC_INTERVAL_MS = 15_000;
const SYNC_SETTLE_MS = 1_200;
const INITIAL_SYNC_QUIET_MS = 2_500;
const HISTORY_FLUSH_MS = 1_200;
const FULL_SYNC_INTERVAL_MS = 300_000;
const BACKFILL_CONCURRENCY = 4;
const BACKFILL_TIMEOUT_MS = 2_500;
const BACKFILL_PAGE_SIZE = 100;
const BACKFILL_MAX_REQUESTS_PER_CHAT = 40;
const BACKFILL_MAX_DURATION_MS = 180_000;
let lastFullSyncRequestAt = 0;

function log(message) {
    process.stderr.write(`[WspTerm Sync] ${message}\n`);
}

function normalizeTimestamp(value) {
    if (value === null || value === undefined) return value;

    if (typeof value === "number") return value;

    if (typeof value === "bigint") return Number(value);

    if (typeof value === "string" && /^\d+$/.test(value)) {
        return Number(value);
    }

    if (typeof value === "object" && value.low !== undefined) {
        const low = Number(value.low) >>> 0;
        const high = Number(value.high ?? 0);
        const result = high * 4294967296 + low;
        return Number.isSafeInteger(result) ? result : low;
    }

    return value;
}

function emitSync(state, message = "") {
    emit("sync.status", {
        state,
        message,
        timestamp: Math.floor(Date.now() / 1000),
        chats: chats.size,
        messages: messages.size,
        backfillDone,
        backfillTotal,
    });
}

function scheduleSynced() {
    clearTimeout(syncSettleTimer);
    syncSettleTimer = setTimeout(() => {
        syncSettleTimer = null;
        emitSync("synced");
    }, SYNC_SETTLE_MS);
}

function messageTimestampOf(message) {
    return Number(normalizeTimestamp(message?.messageTimestamp ?? 0)) || 0;
}

function oldestMessageForChat(chatId) {
    const list = chatMessagesFor(chatId);

    if (!list.length) return null;

    list.sort((left, right) => messageTimestampOf(left) - messageTimestampOf(right));

    return list[0];
}

function recentChatTimestamp(chatId) {
    const list = chatMessagesFor(chatId);

    if (list.length) {
        return list.reduce(
            (max, message) => Math.max(max, messageTimestampOf(message)),
            0
        );
    }

    const chat = chats.get(findChatKey(chatId));
    return Number(normalizeTimestamp(chat?.conversationTimestamp ?? 0)) || 0;
}

function isBackfillChat(chatId) {
    return typeof chatId === "string"
        && chatId.length > 0
        && chatId !== "status@broadcast"
        && !chatId.endsWith("@newsletter")
        && !chatId.endsWith("@broadcast");
}

function scheduleInitialSyncFinish() {
    if (initialSyncComplete || backfillActive) {
        return;
    }

    clearTimeout(initialSyncTimer);
    initialSyncTimer = setTimeout(finishInitialSync, INITIAL_SYNC_QUIET_MS);
}

function finishInitialSync() {
    if (initialSyncComplete || !connectedSocket) {
        return;
    }

    if (!backfillActive) {
        startHistoryBackfill(connectedSocket);
    }
}

function completeInitialSync() {
    if (initialSyncComplete || !connectedSocket) {
        return;
    }

    initialSyncComplete = true;
    initialSyncTimer = null;

    emitSnapshot();
    emit("connection", {
        status: "connected",
    });
    emitSync("synced");
    startSyncLoop();
    saveSnapshot().catch(() => {});

    if (activeChatId) {
        markChatRead(activeChatId).catch(error => {
            log(`Error marking active chat as read: ${error.message}`);
        });
    }
}

function startHistoryBackfill(sock) {
    if (!sock || initialSyncComplete) return;

    const chatIds = [...chats.keys()]
        .filter(isBackfillChat)
        .sort((left, right) => recentChatTimestamp(right) - recentChatTimestamp(left));

    backfillJobs = chatIds.map(chatId => ({
        chatId,
        attempts: 0,
    }));
    backfillInFlight.clear();
    backfillPending = 0;
    backfillDone = 0;
    backfillTotal = backfillJobs.length;
    backfillStartedAt = Date.now();
    backfillActive = true;

    if (!backfillJobs.length) {
        backfillActive = false;
        completeInitialSync();
        return;
    }

    log(`History backfill started for ${backfillJobs.length} chats.`);
    emitSync("syncing", "Loading full history...");
    pumpBackfill();
}

function pumpBackfill() {
    if (!backfillActive) return;

    if (!connectedSocket) {
        abortHistoryBackfill();
        return;
    }

    if (Date.now() - backfillStartedAt > BACKFILL_MAX_DURATION_MS) {
        log("History backfill time limit reached.");
        finishHistoryBackfill();
        return;
    }

    while (backfillInFlight.size < BACKFILL_CONCURRENCY && backfillJobs.length) {
        const job = backfillJobs.shift();
        requestHistoryPage(job);
    }

    if (
        backfillInFlight.size === 0
        && backfillJobs.length === 0
        && backfillPending === 0
    ) {
        finishHistoryBackfill();
    }
}

function requestHistoryPage(job) {
    if (!backfillActive || !connectedSocket) return;

    if (job.attempts >= BACKFILL_MAX_REQUESTS_PER_CHAT) {
        pumpBackfill();
        return;
    }

    const chatId = job.chatId;
    const oldest = oldestMessageForChat(chatId);
    const chat = chats.get(findChatKey(chatId));
    let key;
    let timestamp;

    if (oldest?.key?.id && oldest.key.remoteJid) {
        key = oldest.key;
        timestamp = messageTimestampOf(oldest);
    } else {
        key = {
            remoteJid: chatId,
            fromMe: false,
            id: "0",
        };
        timestamp = Number(normalizeTimestamp(chat?.conversationTimestamp ?? 0))
            || Math.floor(Date.now() / 1000);
    }

    const beforeCount = chatMessagesFor(chatId).length;
    const beforeOldest = oldest ? messageTimestampOf(oldest) : 0;
    job.attempts++;

    const entry = {
        job,
        beforeCount,
        beforeOldest,
        timer: null,
        settled: false,
    };

    backfillInFlight.set(chatId, entry);
    entry.timer = setTimeout(() => {
        if (entry.settled) return;

        entry.settled = true;
        backfillInFlight.delete(chatId);
        backfillDone++;
        pumpBackfill();
    }, BACKFILL_TIMEOUT_MS);

    connectedSocket.fetchMessageHistory(
        BACKFILL_PAGE_SIZE,
        key,
        timestamp * 1000
    ).catch(error => {
        if (entry.settled) return;

        entry.settled = true;
        clearTimeout(entry.timer);
        backfillInFlight.delete(chatId);
        backfillDone++;
        log(`History backfill error ${chatId}: ${error.message}`);
        pumpBackfill();
    });
}

function handleBackfillHistorySet() {
    if (!backfillActive) return;

    for (const [chatId, entry] of [...backfillInFlight]) {
        if (entry.settled) continue;

        const list = chatMessagesFor(chatId);
        const oldest = list.length ? messageTimestampOf(list[0]) : 0;
        const gotNew = list.length > entry.beforeCount
            || (oldest > 0 && (entry.beforeOldest === 0 || oldest < entry.beforeOldest));

        if (!gotNew) continue;

        entry.settled = true;
        clearTimeout(entry.timer);
        backfillInFlight.delete(chatId);
        backfillPending++;

        setTimeout(() => {
            backfillPending = Math.max(0, backfillPending - 1);

            if (!backfillActive) return;

            if (entry.job.attempts < BACKFILL_MAX_REQUESTS_PER_CHAT) {
                backfillJobs.unshift(entry.job);
            } else {
                backfillDone++;
            }

            pumpBackfill();
        }, 400);
    }

    emitSync("syncing", "Loading full history...");
}

function finishHistoryBackfill() {
    if (!backfillActive) return;

    backfillActive = false;

    for (const entry of backfillInFlight.values()) {
        entry.settled = true;
        clearTimeout(entry.timer);
    }

    backfillInFlight.clear();
    backfillJobs = [];
    backfillPending = 0;
    log(`History backfill finished: ${messages.size} messages.`);
    completeInitialSync();
}

function abortHistoryBackfill() {
    if (!backfillActive) return;

    backfillActive = false;

    for (const entry of backfillInFlight.values()) {
        entry.settled = true;
        clearTimeout(entry.timer);
    }

    backfillInFlight.clear();
    backfillJobs = [];
    backfillPending = 0;
    backfillDone = 0;
    backfillTotal = 0;
}

function queueHistoryFlush() {
    clearTimeout(historyFlushTimer);
    historyFlushTimer = setTimeout(async () => {
        historyFlushTimer = null;
        emitSnapshot();
        emitSync("synced");
        await saveSnapshot();
    }, HISTORY_FLUSH_MS);
}

function queueAppendFlush() {
    clearTimeout(appendFlushTimer);
    appendFlushTimer = setTimeout(() => {
        appendFlushTimer = null;

        if (!pendingAppendMessages.length) {
            return;
        }

        const batch = pendingAppendMessages.splice(0);

        emit("messages.upsert", {
            messages: batch,
            type: "append",
        });
        emitSync("synced");
    }, HISTORY_FLUSH_MS);
}

function markSyncActivity(message = "") {
    emitSync("syncing", message);
    scheduleSynced();
}

async function runSyncCycle() {
    if (!connectedSocket) {
        return;
    }

    try {
        if (typeof connectedSocket.resyncAppState === "function") {
            await connectedSocket.resyncAppState(ALL_WA_PATCH_NAMES, false);
        }

        emitSync("synced");
    } catch (error) {
        log(`Sync cycle error: ${error.message}`);
        emitSync("offline", "Sync failed");
    }
}

function startSyncLoop() {
    if (syncInterval) {
        return;
    }

    runSyncCycle();
    syncInterval = setInterval(runSyncCycle, SYNC_INTERVAL_MS);
}

async function requestFullHistorySync(sock) {
    if (!sock) {
        return;
    }

    const now = Date.now();

    if (now - lastFullSyncRequestAt < FULL_SYNC_INTERVAL_MS) {
        return;
    }

    lastFullSyncRequestAt = now;

    try {
        await sock.sendPeerDataOperationMessage({
            peerDataOperationRequestType:
                proto.Message.PeerDataOperationRequestType
                    .FULL_HISTORY_SYNC_ON_DEMAND,
            fullHistorySyncOnDemandRequest: {
                requestMetadata: {
                    requestId: `wspterm-${now}`,
                },
                historySyncConfig: {
                    fullSyncDaysLimit: 30,
                    fullSyncSizeMbLimit: 200,
                    storageQuotaMb: 1024,
                    inlineInitialPayloadInE2EeMsg: true,
                    recentSyncDaysLimit: 30,
                    supportCallLogHistory: true,
                    supportGroupHistory: true,
                    onDemandReady: true,
                    completeOnDemandReady: true,
                },
            },
        });
        log("Requested full history sync from phone.");
    } catch (error) {
        log(`Full history sync request failed: ${error.message}`);
    }
}

function emit(type, data) {
    try {
        const output = JSON.stringify(
            { type, data },
            (_key, value) => {
                if (typeof value === "bigint") {
                    return value.toString();
                }

                if (
                    value
                    && typeof value === "object"
                    && typeof value.low === "number"
                    && value.high !== undefined
                    && "unsigned" in value
                ) {
                    return normalizeTimestamp(value);
                }

                return value;
            }
        );

        process.stdout.write(`${output}\n`);
    } catch (error) {
        log(`Error emitting event ${type}: ${error.message}`);
    }
}

function normalizeUnreadCount(value) {
    const count = Number(value);

    if (!Number.isFinite(count)) return 0;

    if (count < 0) return 1;

    return Math.floor(count);
}

function normalizeChat(chat) {
    if (!chat) return chat;

    const normalized = { ...chat };

    if (normalized.unreadCount !== undefined) {
        normalized.unreadCount = normalizeUnreadCount(normalized.unreadCount);
    }

    if (normalized.conversationTimestamp !== undefined) {
        normalized.conversationTimestamp = normalizeTimestamp(
            normalized.conversationTimestamp
        );
    }

    return normalized;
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

function mergeChats(items) {
    if (!Array.isArray(items)) return;

    mergeItems(chats, items.map(normalizeChat));
}

function chatAliasesFor(chatId) {
    const chat = chats.get(findChatKey(chatId));
    const aliases = new Set([chatId]);

    for (const value of [chat?.id, chat?.pnJid, chat?.lid]) {
        if (typeof value === "string" && value) {
            aliases.add(value);
        }
    }

    return aliases;
}

function findChatKey(chatId) {
    if (chats.has(chatId)) return chatId;

    for (const [key, chat] of chats) {
        if (
            chat?.id === chatId
            || chat?.pnJid === chatId
            || chat?.lid === chatId
        ) {
            return key;
        }
    }

    return chatId;
}

function sameChat(left, right) {
    if (!left || !right) return false;
    if (left === right) return true;

    return chatAliasesFor(left).has(right) || chatAliasesFor(right).has(left);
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
        const merged = {
            ...previous,
            ...message,
            key: {
                ...previous.key,
                ...message.key,
            },
        };

        if (merged.messageTimestamp !== undefined) {
            merged.messageTimestamp = normalizeTimestamp(
                merged.messageTimestamp
            );
        }

        messages.set(id, merged);

        if (merged.key?.id) {
            messageIndex.set(merged.key.id, merged);
        }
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

function emitMediaReady(message, id, kind, file) {
    if (IS_LITE) return;

    if (!message?.key?.id || announcedMedia.has(id)) {
        return;
    }

    announcedMedia.add(id);

    emit("media.ready", {
        id: message.key.id,
        chatId: message.key.remoteJid ?? "",
        file,
        kind,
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
            log(`Could not load favorites: ${error.message}`);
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
            log(`Error saving favorites: ${error.message}`);
        });

    return saveQueue;
}

async function emitStickersList() {
    if (IS_LITE) return;

    const entries = [];
    const seenPaths = new Set();
    const seenHashes = new Set();

    for (const favorite of favoriteStickers.values()) {
        if (seenPaths.has(favorite.file) || seenHashes.has(favorite.hash)) {
            continue;
        }

        if (!fsSync.existsSync(path.join(MEDIA_DIR, favorite.file))) {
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

        if (!fsSync.existsSync(path.join(MEDIA_DIR, recent.file))) {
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

        if (!fsSync.existsSync(path.join(MEDIA_DIR, file))) {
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
    if (IS_LITE || stickersListTimer) {
        return;
    }

    stickersListTimer = setTimeout(() => {
        stickersListTimer = null;
        emitStickersList().catch(error => {
            log(`Error listing stickers: ${error.message}`);
        });
    }, 100);
}

function normalizeMediaContent(content) {
    if (!content || typeof content !== "object") {
        return content;
    }

    if (!content.url && content.directPath) {
        return {
            ...content,
            url: getUrlFromDirectPath(content.directPath),
        };
    }

    return content;
}

function imageExtension(mimetype) {
    switch (String(mimetype ?? "").toLowerCase()) {
        case "image/png":
            return "png";
        case "image/webp":
            return "webp";
        case "image/gif":
            return "gif";
        default:
            return "jpg";
    }
}

function mediaInfo(message) {
    const content = unwrapMessage(message?.message);

    if (content?.stickerMessage) {
        return {
            kind: "sticker",
            field: "stickerMessage",
            content: normalizeMediaContent(content.stickerMessage),
            file: null,
        };
    }

    if (content?.imageMessage) {
        return {
            kind: "image",
            field: "imageMessage",
            content: normalizeMediaContent(content.imageMessage),
            extension: imageExtension(content.imageMessage.mimetype),
        };
    }

    return null;
}

async function downloadMediaContent(sock, kind, field, content, id, target) {
    if (IS_LITE || !sock) return false;
    if (fsSync.existsSync(target)) {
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
                [field]: content,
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
        log(`Could not download ${kind} ${id}: ${error.message}`);
        return false;
    }
}

async function downloadStickerContent(sock, sticker, id, target) {
    return downloadMediaContent(
        sock,
        "sticker",
        "stickerMessage",
        normalizeMediaContent(sticker),
        id,
        target
    );
}

function enqueueMedia(sock, message) {
    if (IS_LITE || !sock || !message?.key?.id) return;

    const info = mediaInfo(message);

    if (!info) return;

    const id = mediaIdFromKey(message.key);

    if (!id) return;

    const extension = info.kind === "sticker" ? "webp" : info.extension;
    const file = `${id}.${extension}`;
    const target = path.join(MEDIA_DIR, file);

    if (fsSync.existsSync(target)) {
        emitMediaReady(message, id, info.kind, file);
        return;
    }

    if (downloadingMedia.has(id) || queuedMedia.has(id)) {
        return;
    }

    queuedMedia.add(id);
    mediaQueue.push({
        sock,
        message,
        id,
        kind: info.kind,
        field: info.field,
        content: info.content,
        file,
        target,
    });
    drainMediaQueue();
}

function drainMediaQueue() {
    while (activeMediaDownloads < 4 && mediaQueue.length) {
        const job = mediaQueue.shift();
        queuedMedia.delete(job.id);
        downloadingMedia.add(job.id);
        activeMediaDownloads++;

        (async () => {
            try {
                const saved = await downloadMediaContent(
                    job.sock,
                    job.kind,
                    job.field,
                    job.content,
                    job.id,
                    job.target
                );

                if (saved) {
                    emitMediaReady(job.message, job.id, job.kind, job.file);

                    if (job.kind === "sticker") {
                        scheduleStickersList();
                    }

                    log(`${job.kind === "sticker" ? "Sticker" : "Image"} saved: ${job.id}`);
                }
            } catch (error) {
                log(`Media download error ${job.id}: ${error.message}`);
            } finally {
                downloadingMedia.delete(job.id);
                activeMediaDownloads--;
                drainMediaQueue();
            }
        })();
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
    if (IS_LITE || !sock || !Array.isArray(stickers) || !stickers.length) {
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
                ? `Favorite ${hash.slice(0, 6)}`
                : `Recent ${hash.slice(0, 6)}`,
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
    if (IS_LITE) return;

    for (const item of items) {
        pendingHistoryStickers.push(item);
    }
}

async function processPendingHistoryStickers(sock) {
    if (IS_LITE || !sock) return;

    for (const item of pendingHistoryStickers.splice(0)) {
        await processStickerMetadata(sock, [item.sticker], item.source);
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

        throw new Error("unexpected end of buffer");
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
                throw new Error("invalid length");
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
    if (IS_LITE) return;

    const stickers = extractPdoStickerMessages(message);

    if (!stickers.length) {
        return;
    }

    await processStickerMetadata(sock, stickers, "recent");
    log(`Recent stickers from WhatsApp: ${recentStickers.size}`);
}

async function requestRecentStickers(sock) {
    if (IS_LITE || !sock) {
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
        log("Requesting recent stickers from phone...");
    } catch (error) {
        log(`Could not request recent stickers: ${error.message}`);
    }
}

async function refreshFavoriteStickers(sock) {
    if (IS_LITE) return;
    if (!sock || favoritesRefreshing) {
        return;
    }

    if (Date.now() - favoritesRefreshedAt < 30_000) {
        return;
    }

    favoritesRefreshing = true;
    favoritesRefreshedAt = Date.now();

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
                    log(`App state snapshot ${name}: ${error.message}`);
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
                    log(`App state patches ${name}: ${error.message}`);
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
                        message: { stickerMessage: normalizeMediaContent(action) },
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
                        `Could not download favorite `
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
                    name: `Favorite ${hash.slice(0, 6)}`,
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
        log(`Could not read favorite stickers: ${error.message}`);
    } finally {
        favoritesRefreshing = false;
    }

}

function processStickers(sock, items) {
    if (IS_LITE || !Array.isArray(items)) {
        return;
    }

    for (const message of items) {
        enqueueMedia(sock, message);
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

        mergeChats(snapshot.chats);
        mergeItems(contacts, snapshot.contacts);
        mergeMessages(snapshot.messages);

        for (const chat of snapshot.chats ?? []) {
            mergeMessages(chat.messages);
        }

        log(
            `Snapshot loaded: ${chats.size} chats, `
            + `${contacts.size} contacts, `
            + `${messages.size} messages.`
        );
    } catch (error) {
        if (error.code === "ENOENT") {
            log("No previous snapshot found. A new one will be created.");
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
                `Saved: ${snapshot.chats.length} chats, `
                + `${snapshot.contacts.length} contacts, `
                + `${snapshot.messages.length} messages.`
            );
        })
        .catch(error => {
            log(`Error saving data: ${error.message}`);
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
    log("========== HISTORY ==========");
    log(`Chats received: ${history.chats?.length ?? 0}`);
    log(`Contacts received: ${history.contacts?.length ?? 0}`);
    log(`Messages received: ${history.messages?.length ?? 0}`);
    log(`isLatest: ${history.isLatest ?? false}`);
    log(`Progress: ${history.progress ?? "n/a"}`);
    log(`Sync type: ${history.syncType ?? "n/a"}`);
    log("============================");
}

async function handleDeleteChat(command) {
    const chatId = command.data?.chatId;

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("delete.result", {
            ok: false,
            error: "Invalid chat.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("delete.result", {
            ok: false,
            chatId,
            error: "WhatsApp is not connected yet.",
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

                if (message?.key?.id) {
                    messageIndex.delete(message.key.id);
                }
            }
        }

        await saveSnapshot();

        emit("delete.result", {
            ok: true,
            chatId,
        });

        log(`Chat deleted: ${chatId}.`);
    } catch (error) {
        log(`Error deleting chat ${chatId}: ${error.message}`);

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
            error: "Invalid chat.",
        });
        return;
    }

    if (typeof encoded !== "string" || !encoded.trim()) {
        emit("send.result", {
            ok: false,
            error: "Invalid sticker.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("send.result", {
            ok: false,
            error: "WhatsApp is not connected yet.",
        });
        return;
    }

    try {
        const buffer = Buffer.from(encoded, "base64");

        if (!buffer.length) {
            throw new Error("The sticker is empty.");
        }

        const sentMessage = await connectedSocket.sendMessage(
            chatId,
            { sticker: buffer }
        );

        if (!sentMessage) {
            throw new Error("Baileys did not return the sent message.");
        }

        mergeMessages([sentMessage]);

        const id = mediaIdFromKey(sentMessage.key);

        if (id) {
            await fs.mkdir(MEDIA_DIR, { recursive: true });
            await fs.writeFile(path.join(MEDIA_DIR, `${id}.webp`), buffer);
            emitMediaReady(sentMessage, id, "sticker", `${id}.webp`);
            scheduleStickersList();
        }

        await saveSnapshot();

        emit("send.result", {
            ok: true,
            chatId,
            message: sentMessage,
        });

        log(`Sticker sent to ${chatId}.`);
    } catch (error) {
        log(`Error sending sticker: ${error.message}`);

        emit("send.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function handleSendImage(command) {
    const chatId = command.data?.chatId;
    const encoded = command.data?.data;
    const mimetype = command.data?.mimetype || "image/jpeg";
    const caption = typeof command.data?.caption === "string"
        ? command.data.caption.trim()
        : "";

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("send.result", {
            ok: false,
            error: "Invalid chat.",
        });
        return;
    }

    if (typeof encoded !== "string" || !encoded.trim()) {
        emit("send.result", {
            ok: false,
            error: "Invalid image.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("send.result", {
            ok: false,
            error: "WhatsApp is not connected yet.",
        });
        return;
    }

    try {
        const buffer = Buffer.from(encoded, "base64");

        if (!buffer.length) {
            throw new Error("The image is empty.");
        }

        const payload = {
            image: buffer,
            mimetype,
        };

        if (caption) {
            payload.caption = caption;
        }

        const sentMessage = await connectedSocket.sendMessage(chatId, payload);

        if (!sentMessage) {
            throw new Error("Baileys did not return the sent message.");
        }

        mergeMessages([sentMessage]);

        const id = mediaIdFromKey(sentMessage.key);

        if (id) {
            const extension = imageExtension(mimetype);
            const file = `${id}.${extension}`;
            await fs.mkdir(MEDIA_DIR, { recursive: true });
            await fs.writeFile(path.join(MEDIA_DIR, file), buffer);
            emitMediaReady(sentMessage, id, "image", file);
        }

        await saveSnapshot();

        emit("send.result", {
            ok: true,
            chatId,
            message: sentMessage,
        });

        log(`Image sent to ${chatId}.`);
    } catch (error) {
        log(`Error sending image: ${error.message}`);

        emit("send.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function handleMediaRequest(command) {
    if (IS_LITE || !connectedSocket) {
        return;
    }

    const items = Array.isArray(command.data?.items)
        ? command.data.items
        : [];

    for (const item of items) {
        const id = typeof item?.id === "string" ? item.id : "";

        if (!id) {
            continue;
        }

        const message = messageIndex.get(id);

        if (message) {
            enqueueMedia(connectedSocket, message);
        }
    }
}

function chatMessagesFor(chatId) {
    const list = [];
    const aliases = chatAliasesFor(chatId);

    for (const message of messages.values()) {
        if (!aliases.has(message?.key?.remoteJid)) {
            continue;
        }

        if (!message.key.id) {
            continue;
        }

        list.push(message);
    }

    list.sort((a, b) => {
        const left = Number(a.messageTimestamp ?? 0);
        const right = Number(b.messageTimestamp ?? 0);
        return left - right;
    });

    return list;
}

function latestMessageFor(chatId) {
    const list = chatMessagesFor(chatId);
    return list.length ? list[list.length - 1] : null;
}

function setChatUnread(chatId, count) {
    const key = findChatKey(chatId);
    const existing = chats.get(key) ?? { id: chatId };
    const updated = {
        ...existing,
        unreadCount: normalizeUnreadCount(count),
    };

    chats.set(key, updated);

    return updated;
}

async function markChatRead(chatId, extraMessages = []) {
    if (!connectedSocket) {
        emit("read.result", {
            ok: false,
            chatId,
            error: "WhatsApp is not connected yet.",
        });
        return;
    }

    const list = chatMessagesFor(chatId);
    const incoming = list.filter(message => !message.key.fromMe);
    const latest = latestMessageFor(chatId);

    for (const message of extraMessages) {
        if (
            message?.key?.remoteJid === chatId
            && message?.key?.id
            && !message.key.fromMe
        ) {
            incoming.push(message);
        }
    }

    const keys = [];
    const seen = new Set();

    for (const message of incoming.slice(-100)) {
        const id = message.key.id;

        if (!id || seen.has(id)) continue;

        seen.add(id);
        keys.push(message.key);
    }

    try {
        if (keys.length) {
            await connectedSocket.readMessages(keys);
        }

        if (latest) {
            await connectedSocket.chatModify(
                {
                    markRead: true,
                    lastMessages: [latest],
                },
                chatId
            );
        }

        const updated = setChatUnread(chatId, 0);
        emit("chats.update", [updated]);
        emit("read.result", { ok: true, chatId });
        await saveSnapshot();
    } catch (error) {
        log(`Error marking chat as read ${chatId}: ${error.message}`);
        emit("read.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function markChatUnread(chatId) {
    if (!connectedSocket) {
        emit("read.result", {
            ok: false,
            chatId,
            error: "WhatsApp is not connected yet.",
        });
        return;
    }

    const latest = latestMessageFor(chatId);

    try {
        if (latest) {
            await connectedSocket.chatModify(
                {
                    markRead: false,
                    lastMessages: [latest],
                },
                chatId
            );
        }

        const updated = setChatUnread(chatId, 1);
        emit("chats.update", [updated]);
        emit("read.result", { ok: true, chatId });
        await saveSnapshot();
    } catch (error) {
        log(`Error marking chat as unread ${chatId}: ${error.message}`);
        emit("read.result", {
            ok: false,
            chatId,
            error: error.message,
        });
    }
}

async function handleChatOpen(command) {
    const chatId = command.data?.chatId;

    if (typeof chatId !== "string" || !chatId.trim()) {
        return;
    }

    activeChatId = chatId;
    await markChatRead(chatId);
}

function handleChatClose(command) {
    const chatId = command.data?.chatId;

    if (!chatId || activeChatId === chatId) {
        activeChatId = null;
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

    if (command?.type === "sendImage") {
        await handleSendImage(command);
        return;
    }

    if (command?.type === "media.request") {
        await handleMediaRequest(command);
        return;
    }

    if (command?.type === "chat.open") {
        await handleChatOpen(command);
        return;
    }

    if (command?.type === "chat.close") {
        handleChatClose(command);
        return;
    }

    if (command?.type === "markUnread") {
        const chatId = command.data?.chatId;

        if (typeof chatId === "string" && chatId.trim()) {
            await markChatUnread(chatId);
        }

        return;
    }

    if (command?.type === "stickers.request") {
        if (IS_LITE) return;

        emitStickersList().catch(error => {
            log(`Error listing stickers: ${error.message}`);
        });

        (async () => {
            await processPendingHistoryStickers(connectedSocket);
            await refreshFavoriteStickers(connectedSocket);
            requestRecentStickers(connectedSocket);
            await emitStickersList();
        })().catch(error => {
            log(`Error updating stickers: ${error.message}`);
        });

        return;
    }

    if (command?.type !== "send") {
        return;
    }

    const chatId = command.data?.chatId;
    const text = command.data?.text;

    if (typeof chatId !== "string" || !chatId.trim()) {
        emit("send.result", {
            ok: false,
            error: "Invalid chat.",
        });
        return;
    }

    if (typeof text !== "string" || !text.trim()) {
        emit("send.result", {
            ok: false,
            error: "The message is empty.",
        });
        return;
    }

    if (!connectedSocket) {
        emit("send.result", {
            ok: false,
            error: "WhatsApp is not connected yet.",
        });
        return;
    }

    try {
        const sentMessage = await connectedSocket.sendMessage(
            chatId,
            { text: text.trim() }
        );

        if (!sentMessage) {
            throw new Error("Baileys did not return the sent message.");
        }

        mergeMessages([sentMessage]);

        await saveSnapshot();

        emit("send.result", {
            ok: true,
            chatId,
            message: sentMessage,
        });

        log(`Message sent to ${chatId}.`);
    } catch (error) {
        log(`Error sending message: ${error.message}`);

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
        log("Received an invalid JSON command.");
        return;
    }

    handleCommand(command).catch(error => {
        log(`Error processing command: ${error.message}`);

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
            log("SYNC STATUS:");
            log(`Type: ${status.syncType ?? "n/a"}`);
            log(`Status: ${status.status ?? "n/a"}`);
            log(`Explicit: ${status.explicit ?? "n/a"}`);
        });

        sock.ev.on("messaging-history.set", async history => {
            printHistoryDiagnostics(history);

            mergeChats(history.chats);
            mergeItems(contacts, history.contacts);
            mergeMessages(history.messages);

            log(`Total unique messages: ${messages.size}`);

            if (!initialSyncComplete) {
                if (backfillActive) {
                    handleBackfillHistorySet();
                    await saveSnapshot();
                    return;
                }

                emitSync("syncing", "Syncing all messages...");
                scheduleInitialSyncFinish();
                await saveSnapshot();
                return;
            }

            emitSync("syncing", "Syncing history...");
            queueHistoryFlush();
            await saveSnapshot();
        });

        sock.ev.on("connection.update", ({
            connection,
            qr,
            lastDisconnect,
        }) => {
            if (qr) {
                log("QR generated. Waiting for device linking...");

                qrcode.generate(qr, { small: true }, code => {
                    emit("qr", { code });
                });
            }

            if (connection === "open") {
                connectedSocket = sock;

                log("WhatsApp connected.");

                if (!initialSyncComplete) {
                    emitSync("syncing", "Syncing all messages...");
                    scheduleInitialSyncFinish();
                    requestFullHistorySync(sock);

                    if (activeChatId) {
                        markChatRead(activeChatId).catch(error => {
                            log(`Error marking active chat as read: ${error.message}`);
                        });
                    }
                } else {
                    emit("connection", {
                        status: "connected",
                    });
                    startSyncLoop();
                    markSyncActivity("Syncing messages...");
                    requestFullHistorySync(sock);

                    if (activeChatId) {
                        markChatRead(activeChatId).catch(error => {
                            log(`Error marking active chat as read: ${error.message}`);
                        });
                    }
                }
            }

            if (connection === "close") {
                if (connectedSocket === sock) {
                    connectedSocket = null;
                }

                emitSync("offline", "Connection lost");

                if (syncSettleTimer) {
                    clearTimeout(syncSettleTimer);
                    syncSettleTimer = null;
                }

                clearTimeout(initialSyncTimer);
                initialSyncTimer = null;
                abortHistoryBackfill();

                const code =
                    lastDisconnect?.error?.output?.statusCode;

                log(`Connection closed: ${code ?? "unknown"}`);

                emit("connection", {
                    status: "disconnected",
                    code: code ?? null,
                });

                if (code === DisconnectReason.loggedOut) {
                    log("Session logged out. It will not reconnect.");

                    if (syncInterval) {
                        clearInterval(syncInterval);
                        syncInterval = null;
                    }

                    return;
                }

                if (reconnectTimer) {
                    clearTimeout(reconnectTimer);
                }

                log("Reconnecting in 3 seconds...");

                reconnectTimer = setTimeout(() => {
                    isStarting = false;

                    start().catch(error => {
                        log(`Error reconnecting: ${error.message}`);
                    });
                }, 3000);
            }
        });

        sock.ev.on("messages.upsert", async event => {
            const received = event.messages ?? [];

            mergeMessages(received);

            log(
                `New messages: ${received.length} `
                + `(type: ${event.type ?? "unknown"})`
            );

            log(`Total unique messages: ${messages.size}`);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            if (event.type === "append") {
                pendingAppendMessages.push(...received);
                emitSync("syncing", "Syncing history...");
                queueAppendFlush();
                await saveSnapshot();
                return;
            }

            markSyncActivity("Syncing messages...");

            emit("messages.upsert", {
                messages: received,
                type: event.type ?? "unknown",
            });

            if (event.type === "notify") {
                const unreadUpdates = [];

                for (const message of received) {
                    const chatId = message?.key?.remoteJid;

                    if (!chatId || message?.key?.fromMe) {
                        continue;
                    }

                    if (
                        chatId === "status@broadcast"
                        || chatId.endsWith("@newsletter")
                        || chatId.endsWith("@broadcast")
                    ) {
                        continue;
                    }

                    if (sameChat(chatId, activeChatId)) {
                        markChatRead(chatId, [message]).catch(error => {
                            log(`Error marking active chat as read: ${error.message}`);
                        });
                        continue;
                    }

                    const existing = chats.get(findChatKey(chatId)) ?? { id: chatId };
                    const updated = setChatUnread(
                        chatId,
                        normalizeUnreadCount(existing.unreadCount) + 1
                    );

                    unreadUpdates.push(updated);
                }

                if (unreadUpdates.length) {
                    emit("chats.update", unreadUpdates);
                }
            }

            for (const message of received) {
                processRecentStickerBootstrap(sock, message).catch(error => {
                    log(`Error processing recent stickers: ${error.message}`);
                });
            }

            await saveSnapshot();
        });

        sock.ev.on("messages.update", async updates => {
            updateMessages(updates);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            emit("messages.update", updates);
            markSyncActivity("Syncing messages...");
            await saveSnapshot();
        });

        sock.ev.on("chats.upsert", async items => {
            mergeChats(items);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            emit("chats.upsert", items.map(normalizeChat));
            markSyncActivity("Syncing chats...");
            await saveSnapshot();
        });

        sock.ev.on("chats.update", async items => {
            mergeChats(items);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            emit("chats.update", items.map(normalizeChat));
            markSyncActivity("Syncing chats...");
            await saveSnapshot();
        });

        sock.ev.on("contacts.upsert", async items => {
            mergeItems(contacts, items);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            emit("contacts.upsert", items);
            await saveSnapshot();
        });

        sock.ev.on("contacts.update", async items => {
            mergeItems(contacts, items);

            if (!initialSyncComplete) {
                emitSync(
                    "syncing",
                    backfillActive
                        ? "Loading full history..."
                        : "Syncing all messages..."
                );

                if (!backfillActive) {
                    scheduleInitialSyncFinish();
                }

                await saveSnapshot();
                return;
            }

            emit("contacts.update", items);
            await saveSnapshot();
        });

    } finally {
        isStarting = false;
    }
}

if (!IS_LITE) {
    installHistoryStickerCapture();
}

await loadSnapshot();

if (!IS_LITE) {
    await loadStickerFavorites();
}

emitSync("syncing", "Connecting to WhatsApp...");

start().catch(error => {
    log(`Fatal error: ${error.stack ?? error}`);
    process.exit(1);
});

