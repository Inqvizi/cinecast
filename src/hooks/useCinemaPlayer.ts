import { useCallback, useEffect, useRef, useState } from 'react';
import Hls from 'hls.js';
import { getApiBaseUrl } from '../lib/env';
import { computeSyncDecision, type ClockSyncTracker } from '../lib/syncEngine';
import type { MediaInfo, PlaybackAction, RoomState, SyncStatus } from '../types/protocol';

interface UseCinemaPlayerOptions {
  videoRef: React.RefObject<HTMLVideoElement | null>;
  serverPort: number;
  remoteBaseUrl?: string | null;
  streamToken?: string | null;
  hostToken?: string | null;
  roomState: RoomState;
  clock: ClockSyncTracker;
  active: boolean;
  onControl: (action: PlaybackAction, mediaTime: number) => void;
  onTelemetry: (driftMs: number | null, status: SyncStatus) => void;
  onError?: (message: string) => void;
}

interface HlsSeekResponse {
  restarted: boolean;
  hlsStartOffset: number;
  hlsGeneration: number;
}

export function useCinemaPlayer({
  videoRef,
  serverPort,
  remoteBaseUrl,
  streamToken,
  hostToken,
  roomState,
  clock,
  active,
  onTelemetry,
  onError,
}: UseCinemaPlayerOptions) {
  const [mediaInfo, setMediaInfo] = useState<MediaInfo | null>(null);
  const [activeAudioTrack, setActiveAudioTrack] = useState(0);
  const [activeSubtitleId, setActiveSubtitleId] = useState<string | null>(null);
  const [subtitleFontSize, setSubtitleFontSize] = useState<'sm' | 'md' | 'lg'>('md');
  const [subtitleOffsetSec, setSubtitleOffsetSec] = useState(0);
  const [localStatus, setLocalStatus] = useState<SyncStatus>('synced');
  const [localDriftMs, setLocalDriftMs] = useState<number | null>(null);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [bufferedEnd, setBufferedEnd] = useState(0);
  const [hlsStartOffset, setHlsStartOffset] = useState(0);
  const [hlsGeneration, setHlsGeneration] = useState(0);
  const [hlsSeeking, setHlsSeeking] = useState(false);

  const hlsRef = useRef<Hls | null>(null);
  const isRemoteUpdateRef = useRef(false);
  const seekInFlightRef = useRef(false);
  const loadedEndRef = useRef(0);
  const cueOriginalsRef = useRef<WeakMap<VTTCue, { start: number; end: number }>>(new WeakMap());
  const onTelemetryRef = useRef(onTelemetry);
  onTelemetryRef.current = onTelemetry;
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const refreshMediaInfo = useCallback(async () => {
    try {
      const res = await fetch(`${getApiBaseUrl(serverPort, remoteBaseUrl)}/api/media/info`);
      if (res.ok) {
        const info = (await res.json()) as MediaInfo | null;
        setMediaInfo(info);
        if (info) {
          if (info.duration > 0) setDuration(info.duration);
          setHlsStartOffset(info.hlsStartOffset ?? 0);
          setHlsGeneration(info.hlsGeneration ?? 0);
        }
      }
    } catch {
      // Ignore transient network errors.
    }
  }, [serverPort, remoteBaseUrl]);

  // Fetch media metadata whenever media revision changes.
  useEffect(() => {
    setActiveAudioTrack(0);
    setActiveSubtitleId(null);
    if (roomState.mediaRevision === 0) {
      setMediaInfo(null);
      setHlsStartOffset(0);
      setHlsGeneration(0);
      loadedEndRef.current = 0;
      return;
    }
    void refreshMediaInfo();
  }, [roomState.mediaRevision, refreshMediaInfo]);

  const requestHlsRestart = useCallback(
    async (targetMovieTime: number) => {
      if (seekInFlightRef.current) return;
      seekInFlightRef.current = true;
      setHlsSeeking(true);
      try {
        const base = getApiBaseUrl(serverPort, remoteBaseUrl);
        const query = streamToken ? `?key=${encodeURIComponent(streamToken)}` : '';
        const headers: Record<string, string> = { 'content-type': 'application/json' };
        if (hostToken && !remoteBaseUrl) {
          headers['x-host-token'] = hostToken;
        }
        const res = await fetch(`${base}/hls/seek${query}`, {
          method: 'POST',
          headers,
          body: JSON.stringify({ time: Math.max(0, targetMovieTime) }),
        });
        if (res.ok) {
          const data = (await res.json()) as HlsSeekResponse;
          loadedEndRef.current = 0;
          setHlsStartOffset(data.hlsStartOffset);
          setHlsGeneration(data.hlsGeneration);
        }
      } catch {
        onErrorRef.current?.('HLS seek failed');
      } finally {
        seekInFlightRef.current = false;
        setHlsSeeking(false);
      }
    },
    [serverPort, remoteBaseUrl, streamToken, hostToken]
  );

  // Attach hls.js to video element for Cinema Mode Web HLS transport.
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video || !mediaInfo) {
      hlsRef.current?.destroy();
      hlsRef.current = null;
      return;
    }

    const src = `${getApiBaseUrl(serverPort, remoteBaseUrl)}/hls/master.m3u8?rev=${mediaInfo.revision}&gen=${hlsGeneration}`;
    let hls: Hls | null = null;

    if (Hls.isSupported()) {
      hls = new Hls({
        enableWorker: true,
        lowLatencyMode: false,
        backBufferLength: 30,
      });
      hlsRef.current = hls;
      hls.loadSource(src);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        if (hls && activeAudioTrack < hls.audioTracks.length) {
          hls.audioTrack = activeAudioTrack;
        }
      });
      hls.on(Hls.Events.LEVEL_UPDATED, (_event, data) => {
        if (Number.isFinite(data.details.totalduration)) {
          loadedEndRef.current = data.details.totalduration;
          setBufferedEnd(hlsStartOffset + data.details.totalduration);
        }
      });
      hls.on(Hls.Events.ERROR, (_event, data) => {
        if (data.fatal) {
          if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
            hls?.startLoad();
          } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
            hls?.recoverMediaError();
          }
          onErrorRef.current?.(`HLS ${data.type}: ${data.details}`);
        }
      });
    } else if (video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = src;
    }

    return () => {
      hls?.destroy();
      hlsRef.current = null;
    };
    // Intentionally recreate only when revision, generation, remote URL, or active state changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, mediaInfo?.revision, hlsGeneration, serverPort, remoteBaseUrl, videoRef]);

  // Strictly per-viewer audio track switching — never emits room sync events.
  const selectAudioTrack = useCallback((index: number) => {
    setActiveAudioTrack(index);
    const hls = hlsRef.current;
    if (hls && index >= 0 && index < hls.audioTracks.length) {
      hls.audioTrack = index;
    }
  }, []);

  // Subtitle font size CSS variable.
  useEffect(() => {
    const map = { sm: '1rem', md: '1.25rem', lg: '1.6rem' };
    document.documentElement.style.setProperty('--subtitle-font-size', map[subtitleFontSize]);
  }, [subtitleFontSize]);

  // Apply subtitle offset relative to original VTTCue timings, compensating for HLS -ss start offset
  // so subtitles stay aligned even after jumping to e.g. 01:45:00.
  const applySubtitleOffset = useCallback(
    (offsetSec: number, startOffsetSec: number) => {
      const video = videoRef.current;
      if (!video) return;
      const effectiveOffset = offsetSec - startOffsetSec;
      for (let i = 0; i < video.textTracks.length; i++) {
        const track = video.textTracks[i];
        if (!activeSubtitleId) {
          track.mode = 'disabled';
          continue;
        }
        if (track.mode !== 'showing' || !track.cues) continue;
        for (let j = 0; j < track.cues.length; j++) {
          const cue = track.cues[j] as VTTCue;
          let orig = cueOriginalsRef.current.get(cue);
          if (!orig) {
            orig = { start: cue.startTime, end: cue.endTime };
            cueOriginalsRef.current.set(cue, orig);
          }
          const shiftedStart = orig.start + effectiveOffset;
          const shiftedEnd = orig.end + effectiveOffset;
          if (shiftedEnd <= 0) {
            cue.startTime = 0;
            cue.endTime = 0.001;
          } else {
            cue.startTime = Math.max(0, shiftedStart);
            cue.endTime = Math.max(cue.startTime + 0.05, shiftedEnd);
          }
        }
      }
    },
    [videoRef, activeSubtitleId]
  );

  const reapplySubtitleOffset = useCallback(() => {
    applySubtitleOffset(subtitleOffsetSec, hlsStartOffset);
  }, [applySubtitleOffset, subtitleOffsetSec, hlsStartOffset]);

  useEffect(() => {
    applySubtitleOffset(subtitleOffsetSec, hlsStartOffset);
    // Re-apply shortly after load in case the <track> finishes parsing asynchronously.
    const t1 = window.setTimeout(() => applySubtitleOffset(subtitleOffsetSec, hlsStartOffset), 400);
    const t2 = window.setTimeout(() => applySubtitleOffset(subtitleOffsetSec, hlsStartOffset), 1500);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, [subtitleOffsetSec, hlsStartOffset, activeSubtitleId, applySubtitleOffset]);

  // Sync Engine loop accounting for HLS `-ss` start offset and restarting ffmpeg on out-of-window seeks.
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video || !mediaInfo) return;

    const runSync = () => {
      const localMovieTime = hlsStartOffset + video.currentTime;
      const buffering = seekInFlightRef.current || (video.readyState < 3 && roomState.isPlaying);
      const decision = computeSyncDecision(localMovieTime, roomState, clock, buffering);
      const driftMs = Math.round(decision.driftSec * 1000);

      setLocalStatus(decision.status);
      setLocalDriftMs(driftMs);
      setCurrentTime(localMovieTime);
      if (mediaInfo.duration > 0) {
        setDuration(mediaInfo.duration);
      } else if (Number.isFinite(video.duration) && video.duration > 0) {
        setDuration(hlsStartOffset + video.duration);
      }

      // If authoritative target lies outside the current generated HLS window, restart ffmpeg with -ss.
      const loadedEnd = loadedEndRef.current > 0 ? loadedEndRef.current : video.duration || 0;
      const targetOutBefore = decision.targetTimeSec < hlsStartOffset - 1.0;
      const targetOutAfter =
        loadedEnd > 0 && decision.targetTimeSec > hlsStartOffset + loadedEnd + 8.0;

      if (!seekInFlightRef.current && (targetOutBefore || targetOutAfter)) {
        void requestHlsRestart(decision.targetTimeSec);
        onTelemetryRef.current(driftMs, 'buffering');
        return;
      }

      const relTarget = Math.max(0, decision.targetTimeSec - hlsStartOffset);

      isRemoteUpdateRef.current = true;
      try {
        if (decision.shouldSeek && Number.isFinite(relTarget)) {
          video.currentTime = relTarget;
        }
        if (video.playbackRate !== decision.playbackRate) {
          video.playbackRate = decision.playbackRate;
        }
        if (decision.shouldPlay && video.paused && !seekInFlightRef.current) {
          void video.play().catch(() => {
            // Autoplay may be blocked until user interaction.
          });
        } else if (!decision.shouldPlay && !video.paused) {
          video.pause();
        }
      } finally {
        window.setTimeout(() => {
          isRemoteUpdateRef.current = false;
        }, 80);
      }

      onTelemetryRef.current(driftMs, decision.status);
    };

    runSync();
    const timer = window.setInterval(runSync, 1000);
    return () => window.clearInterval(timer);
  }, [active, mediaInfo, roomState, clock, videoRef, hlsStartOffset, requestHlsRestart]);

  // Local <video> listeners emit movie-absolute timestamps (adding hlsStartOffset).
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video) return;

    const handleTimeUpdate = () => {
      if (seekInFlightRef.current) return;
      setCurrentTime(hlsStartOffset + video.currentTime);
      if (video.buffered.length > 0) {
        const end = video.buffered.end(video.buffered.length - 1);
        setBufferedEnd(Math.max(hlsStartOffset + end, hlsStartOffset + loadedEndRef.current));
      }
    };
    const handleProgress = () => {
      if (seekInFlightRef.current) return;
      if (video.buffered.length > 0) {
        const end = video.buffered.end(video.buffered.length - 1);
        setBufferedEnd(Math.max(hlsStartOffset + end, hlsStartOffset + loadedEndRef.current));
      }
    };

    // Room playback controls (play/pause/seek) are sent explicitly by UI actions and
    // keyboard shortcuts. Native <video> events must never echo back to the room server,
    // because HLS manifest reloads and recovery emit synthetic seeked/pause events at 0.
    video.addEventListener('timeupdate', handleTimeUpdate);
    video.addEventListener('progress', handleProgress);

    return () => {
      video.removeEventListener('timeupdate', handleTimeUpdate);
      video.removeEventListener('progress', handleProgress);
    };
  }, [active, videoRef, hlsStartOffset]);

  const activeSubtitle =
    mediaInfo?.subtitles.find((s) => s.id === activeSubtitleId) ?? null;

  return {
    mediaInfo,
    refreshMediaInfo,
    activeAudioTrack,
    selectAudioTrack,
    activeSubtitleId,
    setActiveSubtitleId,
    activeSubtitle,
    subtitleFontSize,
    setSubtitleFontSize,
    subtitleOffsetSec,
    setSubtitleOffsetSec,
    reapplySubtitleOffset,
    localStatus,
    localDriftMs,
    currentTime,
    duration,
    bufferedEnd,
    hlsSeeking,
  };
}
