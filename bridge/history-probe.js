import makeWASocket, {
  makeCacheableSignalKeyStore,
  proto,
  useMultiFileAuthState,
} from '@whiskeysockets/baileys';

import fs from 'node:fs';
import pino from 'pino';

const AUTH_DIR = './auth-data';
const SNAPSHOT_FILE = './data/snapshot.json';
const LOG_FILE = './history-test-log.jsonl';

const TIMEOUT_MS = 90_000;
const HISTORY_COUNT = 20;

let sock;
let timer;
let closing = false;
let requestSent = false;

let onDemandEvents = 0;
let onDemandMessages = 0;
let newMessages = 0;

function log(event, data = {}) {
  const entry = {
    timestamp: new Date().toISOString(),
    event,
    ...data,
  };

  const line = JSON.stringify(entry);

  fs.appendFileSync(LOG_FILE, line + '\n', 'utf8');
  console.log(line);
}

function getAnchor() {
  if (!fs.existsSync(SNAPSHOT_FILE)) {
    throw new Error('No existe snapshot.json');
  }

  const snapshot = JSON.parse(
    fs.readFileSync(SNAPSHOT_FILE, 'utf8')
  );

  const message = snapshot.messages?.[0];

  if (
    !message?.key?.remoteJid ||
    !message?.key?.id ||
    typeof message.key.fromMe !== 'boolean' ||
    !message.messageTimestamp
  ) {
    throw new Error('El mensaje guardado no sirve como ancla');
  }

  const rawTimestamp = Number(message.messageTimestamp);

  if (!Number.isFinite(rawTimestamp) || rawTimestamp <= 0) {
    throw new Error('Timestamp inválido');
  }

  const timestampMs = rawTimestamp > 1e12
    ? Math.trunc(rawTimestamp)
    : Math.trunc(rawTimestamp * 1000);

  const minTimestamp = Date.UTC(2015, 0, 1);
  const maxTimestamp = Date.now() + 24 * 60 * 60 * 1000;

  if (
    timestampMs < minTimestamp ||
    timestampMs > maxTimestamp
  ) {
    throw new Error('Timestamp fuera de rango');
  }

  return {
    key: {
      remoteJid: message.key.remoteJid,
      fromMe: message.key.fromMe,
      id: message.key.id,
    },
    timestampMs,
  };
}

async function finish(reason, exitCode = 0) {
  if (closing) return;

  closing = true;

  if (timer) clearTimeout(timer);

  log('test.summary', {
    reason,
    requestSent,
    onDemandEvents,
    onDemandMessages,
    newMessages,
  });

  try {
    if (sock) {
      sock.end(undefined);
    }
  } catch {
    log('socket.close.warning');
  }

  process.exitCode = exitCode;
}

async function main() {
  if (!fs.existsSync(AUTH_DIR)) {
    throw new Error('No existe auth-data');
  }

  if (!fs.existsSync(SNAPSHOT_FILE)) {
    throw new Error('No existe snapshot.json');
  }

  const anchor = getAnchor();

  log('test.start', {
    anchorValid: true,
    anchorFromMe: anchor.key.fromMe,
    historyCount: HISTORY_COUNT,
    timeoutSeconds: TIMEOUT_MS / 1000,
  });

  const { state, saveCreds } =
    await useMultiFileAuthState(AUTH_DIR);

  const logger = pino({ level: 'silent' });

  sock = makeWASocket({
    logger,
    auth: {
      creds: state.creds,
      keys: makeCacheableSignalKeyStore(state.keys, logger),
    },
    shouldSyncHistoryMessage: () => true,
    syncFullHistory: true,
    fireInitQueries: true,
    markOnlineOnConnect: false,
  });

  sock.ev.on('creds.update', saveCreds);

  sock.ev.on('connection.update', async update => {
    if (closing) return;

    const { connection, lastDisconnect } = update;

    log('connection.update', {
      connection: connection ?? null,
      statusCode:
        lastDisconnect?.error?.output?.statusCode ?? null,
    });

    if (connection === 'open' && !requestSent) {
      requestSent = true;

      try {
        if (typeof sock.fetchMessageHistory !== 'function') {
          throw new Error('fetchMessageHistory no está disponible');
        }

        const sessionId = await sock.fetchMessageHistory(
          HISTORY_COUNT,
          anchor.key,
          anchor.timestampMs
        );

        log('fetchMessageHistory.result', {
          requestSent: true,
          hasSessionId: Boolean(sessionId),
        });
      } catch (error) {
        log('fetchMessageHistory.error', {
          errorName: error?.name ?? 'UnknownError',
          errorMessage: error?.message ?? 'Unknown error',
        });
      }
    }

    if (connection === 'close') {
      await finish('connection_closed', 1);
    }
  });

  sock.ev.on('messaging-history.set', payload => {
    if (closing) return;

    const syncType = payload.syncType ?? null;

    const isOnDemand =
      syncType === proto.HistorySync.HistorySyncType.ON_DEMAND;

    const count = Array.isArray(payload.messages)
      ? payload.messages.length
      : 0;

    if (isOnDemand) {
      onDemandEvents++;
      onDemandMessages += count;
    }

    log('messaging-history.set', {
      syncType,
      isOnDemand,
      messagesCount: count,
      chatsCount: payload.chats?.length ?? 0,
      contactsCount: payload.contacts?.length ?? 0,
      isLatest: payload.isLatest ?? null,
      progress: payload.progress ?? null,
      hasSessionId: Boolean(payload.peerDataRequestSessionId),
    });
  });

  sock.ev.on('messages.upsert', upsert => {
    if (closing) return;

    const count = upsert.messages?.length ?? 0;

    newMessages += count;

    log('messages.upsert', {
      type: upsert.type ?? null,
      batchCount: count,
      totalMessages: newMessages,
    });
  });

  timer = setTimeout(() => {
    void finish('timeout_90s');
  }, TIMEOUT_MS);
}

process.once('SIGINT', () => {
  void finish('interrupted');
});

process.once('SIGTERM', () => {
  void finish('terminated');
});

main().catch(async error => {
  log('fatal.error', {
    errorName: error?.name ?? 'UnknownError',
    errorMessage: error?.message ?? 'Unknown error',
  });

  await finish('fatal_error', 1);
});
