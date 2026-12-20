import { useCallback, useEffect, useRef, useState } from 'react';
import { getWsUrl } from '../lib/env';
import { ClockSyncTracker } from '../lib/syncEngine';
import type {
  AuthRole,
  Participant,
  PlaybackAction,
  RoomMode,
  RoomState,
  ServerWsMessage,
  SyncStatus,
} from '../types/protocol';

export interface AuthCredentials {
  key?: string;
  pin?: string;
  hostToken?: string;
  displayName?: string;
}

export type SignalHandler = (msg: ServerWsMessage) => void;

const DEFAULT_ROOM_STATE: RoomState = {
  mode: 'cinema',
  isPlaying: false,
  mediaTime: 0,
  serverTimestampMs: Date.now(),
  mediaRevision: 0,
  hostOnlyControl: false,
  mediaTitle: null,
  screenShareActive: false,
  screenHostPeerId: null,
};

interface UseRoomSocketOptions {
  serverPort: number;
  remoteBaseUrl?: string | null;
  credentials: AuthCredentials | null;
  onAuthError?: () => void;
}

export function useRoomSocket({
  serverPort,
  remoteBaseUrl,
  credentials,
  onAuthError,
}: UseRoomSocketOptions) {
  const [connected, setConnected] = useState(false);
  const [authenticated, setAuthenticated] = useState(false);
  const [peerId, setPeerId] = useState<string | null>(null);
  const [role, setRole] = useState<AuthRole>('viewer');
  const [streamToken, setStreamToken] = useState<string | null>(null);
  const [roomState, setRoomState] = useState<RoomState>(DEFAULT_ROOM_STATE);
  const [participants, setParticipants] = useState<Participant[]>([]);
  const [pingMs, setPingMs] = useState<number | null>(null);
  const [lastError, setLastError] = useState<string | null>(null);

  const wsRef = useRef<WebSocket | null>(null);
  const clockRef = useRef(new ClockSyncTracker());
  const signalListenersRef = useRef<Set<SignalHandler>>(new Set());
  const onAuthErrorRef = useRef(onAuthError);
  onAuthErrorRef.current = onAuthError;

  const sendRaw = useCallback((payload: Record<string, unknown>) => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(payload));
    }
  }, []);

  const runPingBurst = useCallback(() => {
    // 3 quick NTP-style pings spaced 120ms apart
    for (let i = 0; i < 3; i++) {
      window.setTimeout(() => {
        sendRaw({ type: 'ping', clientTimeMs: Date.now() });
      }, i * 120);
    }
  }, [sendRaw]);

  useEffect(() => {
    if (!credentials) {
      setAuthenticated(false);
      setConnected(false);
      return;
    }

    let disposed = false;
    let reconnectTimer: number | null = null;
    let pingInterval: number | null = null;
    clockRef.current.reset();

    const connect = () => {
      if (disposed) return;
      const ws = new WebSocket(getWsUrl(serverPort, remoteBaseUrl));
      wsRef.current = ws;

      ws.onopen = () => {
        if (disposed) return;
        setConnected(true);
        setLastError(null);
        ws.send(
          JSON.stringify({
            type: 'auth',
            key: credentials.key,
            pin: credentials.pin,
            hostToken: credentials.hostToken,
            displayName: credentials.displayName,
          })
        );
        runPingBurst();
        pingInterval = window.setInterval(runPingBurst, 30_000);
      };

      ws.onmessage = (event) => {
        let msg: ServerWsMessage;
        try {
          msg = JSON.parse(event.data as string) as ServerWsMessage;
        } catch {
          return;
        }

        switch (msg.type) {
          case 'pong': {
            clockRef.current.recordPong(msg.clientTimeMs, msg.serverTimeMs, Date.now());
            setPingMs(clockRef.current.getPingMs());
            break;
          }
          case 'welcome': {
            setAuthenticated(true);
            setPeerId(msg.peerId);
            setRole(msg.role);
            setStreamToken(msg.streamToken);
            setRoomState(msg.state);
            setParticipants(msg.participants);
            setLastError(null);
            break;
          }
          case 'room_state': {
            setRoomState(msg.state);
            break;
          }
          case 'participants': {
            setParticipants(msg.participants);
            break;
          }
          case 'error': {
            setLastError(msg.message);
            if (msg.code === 'unauthorized') {
              setAuthenticated(false);
              onAuthErrorRef.current?.();
            }
            break;
          }
          case 'webrtc_join_stream':
          case 'webrtc_offer':
          case 'webrtc_answer':
          case 'webrtc_ice': {
            for (const listener of signalListenersRef.current) {
              listener(msg);
            }
            break;
          }
        }
      };

      ws.onclose = () => {
        setConnected(false);
        if (pingInterval !== null) {
          window.clearInterval(pingInterval);
          pingInterval = null;
        }
        if (!disposed) {
          reconnectTimer = window.setTimeout(connect, 2000);
        }
      };
    };

    connect();

    return () => {
      disposed = true;
      if (reconnectTimer !== null) window.clearTimeout(reconnectTimer);
      if (pingInterval !== null) window.clearInterval(pingInterval);
      wsRef.current?.close();
      wsRef.current = null;
    };
  }, [serverPort, remoteBaseUrl, credentials, runPingBurst]);

  const sendControl = useCallback(
    (action: PlaybackAction, mediaTime?: number) => {
      sendRaw({ type: 'playback_control', action, mediaTime });
    },
    [sendRaw]
  );

  const sendMode = useCallback(
    (mode: RoomMode) => {
      sendRaw({ type: 'set_mode', mode });
    },
    [sendRaw]
  );

  const sendHostOnly = useCallback(
    (hostOnly: boolean) => {
      sendRaw({ type: 'set_host_only', hostOnly });
    },
    [sendRaw]
  );

  const sendTelemetry = useCallback(
    (driftMs: number | null, syncStatus: SyncStatus) => {
      sendRaw({
        type: 'client_telemetry',
        pingMs: clockRef.current.getPingMs(),
        driftMs,
        syncStatus,
      });
    },
    [sendRaw]
  );

  const sendScreenShareState = useCallback(
    (active: boolean) => {
      sendRaw({ type: 'webrtc_stream_state', active });
    },
    [sendRaw]
  );

  const sendSignal = useCallback(
    (payload: Record<string, unknown>) => {
      sendRaw(payload);
    },
    [sendRaw]
  );

  const subscribeSignals = useCallback((handler: SignalHandler) => {
    signalListenersRef.current.add(handler);
    return () => {
      signalListenersRef.current.delete(handler);
    };
  }, []);

  return {
    connected,
    authenticated,
    peerId,
    role,
    streamToken,
    roomState,
    participants,
    pingMs,
    lastError,
    clock: clockRef.current,
    sendControl,
    sendMode,
    sendHostOnly,
    sendTelemetry,
    sendScreenShareState,
    sendSignal,
    subscribeSignals,
  };
}
