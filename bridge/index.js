
import makeWASocket, {
    useMultiFileAuthState,
    DisconnectReason,
    Browsers,
} from "@whiskeysockets/baileys";

function emit(type, data = {}) {
    process.stdout.write(
        JSON.stringify({ type, data }) + "\n"
    );
}

function log(message) {
    process.stderr.write(`[WspTerm Bridge] ${message}\n`);
}

let reconnecting = false;

async function start() {
    const { state, saveCreds } =
        await useMultiFileAuthState("./auth-test");

    if (!state.creds.registered) {
        log("No hay una sesión registrada.");
        process.exit(1);
    }

    const sock = makeWASocket({
        auth: state,

        browser: Browsers.macOS("Chrome"),

        printQRInTerminal: false,
        syncFullHistory: true,
        fireInitQueries: true,
        markOnlineOnConnect: false,

        logger: {
            level: "silent",
            child() {
                return this;
            },
            trace() {},
            debug() {},
            info() {},
            warn() {},
            error() {},
            fatal() {},
        },
    });

    sock.ev.on("creds.update", saveCreds);

    sock.ev.on("connection.update", (update) => {
        const { connection, lastDisconnect } = update;

        if (connection === "open") {
            reconnecting = false;

            emit("connection", {
                status: "connected",
            });

            log("WhatsApp conectado.");
        }

        if (connection === "close") {
            const statusCode =
                lastDisconnect?.error?.output?.statusCode;

            const loggedOut =
                statusCode === DisconnectReason.loggedOut;

            emit("connection", {
                status: "closed",
                statusCode,
                loggedOut,
            });

            if (loggedOut) {
                log("Sesión cerrada. Es necesario volver a vincular.");
                process.exit(1);
                return;
            }

            if (reconnecting) return;

            reconnecting = true;
            log("Conexión perdida. Reconectando...");

            setTimeout(() => {
                start().catch(error => {
                    reconnecting = false;
                    log(`Error al reconectar: ${error.message}`);
                });
            }, 3000);
        }
    });

    sock.ev.on("chats.upsert", chats => {
        emit("chats.upsert", chats);
    });

    sock.ev.on("chats.update", chats => {
        emit("chats.update", chats);
    });

    sock.ev.on("contacts.upsert", contacts => {
        emit("contacts.upsert", contacts);
    });

    sock.ev.on("contacts.update", contacts => {
        emit("contacts.update", contacts);
    });

    sock.ev.on("messaging-history.set", history => {
        const chats = history.chats ?? [];
        const contacts = history.contacts ?? [];

        emit("history", {
            chats,
            contacts,
            isLatest: history.isLatest ?? false,
        });

        log(
            `Historial recibido: ${chats.length} chats, ` +
            `${contacts.length} contactos.`
        );
    });

    sock.ev.on("messages.upsert", messages => {
        emit("messages.upsert", messages);
    });
}

start().catch(error => {
    log(`Error fatal: ${error.stack ?? error}`);
    process.exit(1);
});

