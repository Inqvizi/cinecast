import { useCallback, useEffect, useRef, useState } from 'react';
import Hls from 'hls.js';
import { getApiBaseUrl } from '../lib/env';
import { computeSyncDecision, type ClockSyncTracker } from '../lib/syncEngine';
import type { MediaInfo, PlaybackAction, RoomState, SyncStatus } from '../types/protocol';

interface UseCinemaPlayerOptions {
  videoRef: React.RefObject<HTMLVideoElement | null>;
  serverPort: number;
  remoteBaseUrl?: string | null;
  roomState: RoomState;
  clock: ClockSyncTracker;
  active: boolean;
  onControl: (action: PlaybackAction, mediaTime: number) => void;
  onTelemetry: (driftMs: number | null, status: SyncStatus) => void;
  onError?: (message: string) => void;
}

export function useCinemaPlayer({
  videoRef,
  serverPort,
  remoteBaseUrl,
  roomState,
  clock,
  active,
  onControl,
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

  const hlsRef = useRef<Hls | null>(null);
  const isRemoteUpdateRef = useRef(false);
  const cueOriginalsRef = useRef<WeakMap<VTTCue, { start: number; end: number }>>(new WeakMap());
  const onControlRef = useRef(onControl);
  onControlRef.current = onControl;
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
        if (info && info.duration > 0) {
          setDuration(info.duration);
        }
      }
    } catch {
      // Ignore transient network errors.
    }
  }, [serverPort, remoteBaseUrl]);

  // Fetch media metadata whenever media revision changes.
  useEffect(() => {
    if (!active || roomState.mediaRevision === 0) {
      setMediaInfo(null);
      return;
    }
    void refreshMediaInfo();
  }, [active, roomState.mediaRevision, refreshMediaInfo]);

  // Attach hls.js to video element for Cinema Mode.
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video || !mediaInfo) {
      hlsRef.current?.destroy();
      hlsRef.current = null;
      return;
    }

    const src = `${getApiBaseUrl(serverPort, remoteBaseUrl)}/hls/master.m3u8?rev=${mediaInfo.revision}`;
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
    // Intentionally recreate only when revision, remote URL, or active state changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, mediaInfo?.revision, serverPort, remoteBaseUrl, videoRef]);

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

  // Apply subtitle offset relative to original VTTCue timings.
  const applySubtitleOffset = useCallback(
    (offsetSec: number) => {
      const video = videoRef.current;
      if (!video) return;
      for (let i = 0; i < video.textTracks.length; i++) {
        const track = video.textTracks[i];
        if (!track.cues) continue;
        for (let j = 0; j < track.cues.length; j++) {
          const cue = track.cues[j] as VTTCue;
          let orig = cueOriginalsRef.current.get(cue);
          if (!orig) {
            orig = { start: cue.startTime, end: cue.endTime };
            cueOriginalsRef.current.set(cue, orig);
          }
          cue.startTime = Math.max(0, orig.start + offsetSec);
          cue.endTime = Math.max(cue.startTime + 0.05, orig.end + offsetSec);
        }
      }
    },
    [videoRef]
  );

  useEffect(() => {
    applySubtitleOffset(subtitleOffsetSec);
  }, [subtitleOffsetSec, activeSubtitleId, applySubtitleOffset]);

  // Sync Engine loop with strict isRemoteUpdate echo-loop guard.
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video || !mediaInfo) return;

    const runSync = () => {
      const buffering = video.readyState < 3 && roomState.isPlaying;
      const decision = computeSyncDecision(video.currentTime, roomState, clock, buffering);
      const driftMs = Math.round(decision.driftSec * 1000);

      setLocalStatus(decision.status);
      setLocalDriftMs(driftMs);
      setCurrentTime(video.currentTime);
      if (mediaInfo.duration > 0) {
        setDuration(mediaInfo.duration);
      } else if (Number.isFinite(video.duration) && video.duration > 0) {
        setDuration(video.duration);
      }

      isRemoteUpdateRef.current = true;
      try {
        if (decision.shouldSeek && Number.isFinite(decision.targetTimeSec)) {
          video.currentTime = decision.targetTimeSec;
        }
        if (video.playbackRate !== decision.playbackRate) {
          video.playbackRate = decision.playbackRate;
        }
        if (decision.shouldPlay && video.paused) {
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
  }, [active, mediaInfo, roomState, clock, videoRef]);

  // Local <video> listeners skip broadcasts when triggered by remote sync.
  useEffect(() => {
    const video = videoRef.current;
    if (!active || !video) return;

    const handleTimeUpdate = () => {
      setCurrentTime(video.currentTime);
      if (video.buffered.length > 0) {
        setBufferedEnd(video.buffered.end(video.buffered.length - 1));
      }
    };
    const handleProgress = () => {
      if (video.buffered.length > 0) {
        setBufferedEnd(video.buffered.end(video.buffered.length - 1));
      }
    };
    const handlePlay = () => {
      if (!isRemoteUpdateRef.current) onControlRef.current('play', video.currentTime);
    };
    const handlePause = () => {
      if (!isRemoteUpdateRef.current) onControlRef.current('pause', video.currentTime);
    };
    const handleSeeked = () => {
      if (!isRemoteUpdateRef.current) onControlRef.current('seek', video.currentTime);
    };

    video.addEventListener('timeupdate', handleTimeUpdate);
    video.addEventListener('progress', handleProgress);
    video.addEventListener('play', handlePlay);
    video.addEventListener('pause', handlePause);
    video.addEventListener('seeked', handleSeeked);

    return () => {
      video.removeEventListener('timeupdate', handleTimeUpdate);
      video.removeEventListener('progress', handleProgress);
      video.removeEventListener('play', handlePlay);
      video.removeEventListener('pause', handlePause);
      video.removeEventListener('seeked', handleSeeked);
    };
  }, [active, videoRef]);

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
    localStatus,
    localDriftMs,
    currentTime,
    duration,
    bufferedEnd,
  };
}
