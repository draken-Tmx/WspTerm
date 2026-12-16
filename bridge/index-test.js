
import makeWASocket, {
    useMultiFileAuthState,
    DisconnectReason,
    Browsers,
} from "@whiskeysockets/baileys";

import qrcode from "qrcode-terminal";
import fs from "node:fs/promises";
import path from "node:path";
import readline from "node:readline";

const AUTH_DIR = "./auth-data";
const DATA_DIR = "./data";
const SNAPSHOT_FILE = path.join(DATA_DIR, "snapshot.json");

const chats = new Map();
const contacts = new Map();
const messages = new Map();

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

async function handleCommand(command) {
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

            logger: {
                level: "silent",
                child() { return this; },
                trace() {},
                debug() {},
                info() {},
                warn() {},
                error() {},
                fatal() {},
            },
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

            await saveSnapshot();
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

await loadSnapshot();

emitSnapshot();

start().catch(error => {
    log(`Error fatal: ${error.stack ?? error}`);
    process.exit(1);
});

