import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getApiBaseUrl } from '../lib/env';
import { computeSyncDecision, type ClockSyncTracker } from '../lib/syncEngine';
import type { MediaInfo, PlaybackAction, RoomState, SyncStatus } from '../types/protocol';

interface MpvEventPayload {
  kind: 'state' | 'user_pause' | 'user_seek' | 'closed';
  paused: boolean;
  timePos: number;
  duration: number;
  buffering: boolean;
  speed: number;
}

interface UseMpvPlayerOptions {
  active: boolean;
  serverPort: number;
  remoteBaseUrl?: string | null;
  streamToken: string | null;
  mediaInfo: MediaInfo | null;
  roomState: RoomState;
  clock: ClockSyncTracker;
  volume: number;
  muted: boolean;
  canControl: boolean;
  activeAudioTrack: number;
  activeSubtitleId: string | null;
  onControl: (action: PlaybackAction, mediaTime: number) => void;
  onTelemetry: (driftMs: number | null, status: SyncStatus) => void;
  onError?: (message: string) => void;
}

export function useMpvPlayer({
  active,
  serverPort,
  remoteBaseUrl,
  streamToken,
  mediaInfo,
  roomState,
  clock,
  volume,
  muted,
  canControl,
  activeAudioTrack,
  activeSubtitleId,
  onControl,
  onTelemetry,
  onError,
}: UseMpvPlayerOptions) {
  const [running, setRunning] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [localStatus, setLocalStatus] = useState<SyncStatus>('synced');
  const [localDriftMs, setLocalDriftMs] = useState<number | null>(null);

  const timeRef = useRef(0);
  const pausedRef = useRef(true);
  const bufferingRef = useRef(false);
  const openedRevisionRef = useRef<string | null>(null);
  const canControlRef = useRef(canControl);
  canControlRef.current = canControl;
  const onControlRef = useRef(onControl);
  onControlRef.current = onControl;
  const onTelemetryRef = useRef(onTelemetry);
  onTelemetryRef.current = onTelemetry;
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const buildStreamUrl = useCallback(() => {
    const base = remoteBaseUrl ? getApiBaseUrl(serverPort, remoteBaseUrl) : `http://127.0.0.1:${serverPort}`;
    const q = streamToken ? `?key=${encodeURIComponent(streamToken)}` : '';
    return `${base}/api/media/stream${q}`;
  }, [remoteBaseUrl, serverPort, streamToken]);

  const openMpv = useCallback(async () => {
    if (!mediaInfo || !streamToken) return;
    const target = buildStreamUrl();
    const startAt = clock.projectMediaTime(roomState);
    try {
      await invoke('mpv_open', {
        target,
        title: mediaInfo.fileName,
        startTime: startAt,
        paused: !roomState.isPlaying,
        volume: muted ? 0 : Math.round(volume * 100),
      });
      setRunning(true);
      setDuration(mediaInfo.duration);
    } catch (err) {
      setRunning(false);
      onErrorRef.current?.(String(err));
    }
  }, [mediaInfo, streamToken, buildStreamUrl, clock, roomState, muted, volume]);

  const stopMpv = useCallback(async () => {
    openedRevisionRef.current = null;
    setRunning(false);
    try {
      await invoke('mpv_stop');
    } catch {
      // Ignore if mpv wasn't running.
    }
  }, []);

  // Automatically open/close mpv when active state or media revision changes.
  useEffect(() => {
    if (!active || !mediaInfo || !streamToken) {
      if (openedRevisionRef.current !== null) {
        void stopMpv();
      }
      return;
    }

    const key = `${remoteBaseUrl ?? 'local'}:${mediaInfo.revision}`;
    if (openedRevisionRef.current !== key) {
      openedRevisionRef.current = key;
      void openMpv();
    }
  }, [active, mediaInfo, streamToken, remoteBaseUrl, openMpv, stopMpv]);

  // Listen to native mpv IPC events emitted by Rust backend.
  useEffect(() => {
    if (!active) return;
    let unlisten: (() => void) | null = null;

    void listen<MpvEventPayload>('cinecast://mpv-event', (event) => {
      const p = event.payload;
      if (p.kind === 'closed') {
        setRunning(false);
        return;
      }

      setRunning(true);
      timeRef.current = p.timePos;
      pausedRef.current = p.paused;
      bufferingRef.current = p.buffering;
      setCurrentTime(p.timePos);
      if (p.duration > 0) {
        setDuration(p.duration);
      }

      if (canControlRef.current) {
        if (p.kind === 'user_pause') {
          onControlRef.current(p.paused ? 'pause' : 'play', p.timePos);
        } else if (p.kind === 'user_seek') {
          onControlRef.current('seek', p.timePos);
        }
      }
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, [active]);

  // Sync engine loop pushing authoritative room state into mpv via JSON IPC.
  useEffect(() => {
    if (!active || !running || !mediaInfo) return;

    const runSync = () => {
      const decision = computeSyncDecision(timeRef.current, roomState, clock, bufferingRef.current);
      const driftMs = Math.round(decision.driftSec * 1000);
      setLocalStatus(decision.status);
      setLocalDriftMs(driftMs);
      onTelemetryRef.current(driftMs, decision.status);

      const shouldSeek = decision.shouldSeek ? decision.targetTimeSec : null;
      const desiredPaused = !decision.shouldPlay;

      if (
        shouldSeek !== null ||
        pausedRef.current !== desiredPaused ||
        Math.abs(decision.playbackRate - 1.0) > 0.01
      ) {
        void invoke('mpv_sync', {
          paused: desiredPaused,
          seekTo: shouldSeek,
          speed: decision.playbackRate,
        }).catch(() => undefined);
      }
    };

    runSync();
    const timer = window.setInterval(runSync, 500);
    return () => window.clearInterval(timer);
  }, [active, running, mediaInfo, roomState, clock]);

  // Mirror local volume / mute into mpv.
  useEffect(() => {
    if (!active || !running) return;
    void invoke('mpv_set_volume', {
      volume: Math.round(volume * 100),
      muted,
    }).catch(() => undefined);
  }, [active, running, volume, muted]);

  // Mirror audio / subtitle selection into mpv (1-indexed aid / sid).
  useEffect(() => {
    if (!active || !running || !mediaInfo) return;
    const audioId = mediaInfo.audioTracks.length > 0 ? activeAudioTrack + 1 : null;
    let subId: number | null = null;
    if (activeSubtitleId) {
      const sub = mediaInfo.subtitles.find((s) => s.id === activeSubtitleId);
      if (sub && sub.source === 'embedded' && typeof sub.index === 'number') {
        subId = sub.index + 1;
      }
    }
    void invoke('mpv_set_tracks', { audioId, subId }).catch(() => undefined);
  }, [active, running, mediaInfo, activeAudioTrack, activeSubtitleId]);

  return {
    running,
    currentTime,
    duration: duration > 0 ? duration : (mediaInfo?.duration ?? 0),
    localStatus,
    localDriftMs,
    reopen: openMpv,
    stop: stopMpv,
  };
}
