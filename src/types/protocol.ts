export type AuthRole = 'host' | 'viewer';
export type RoomMode = 'cinema' | 'screen';
export type SyncStatus = 'synced' | 'soft_sync' | 'buffering' | 'drift';
export type PlaybackAction = 'play' | 'pause' | 'seek';

export interface RoomState {
  mode: RoomMode;
  isPlaying: boolean;
  mediaTime: number;
  serverTimestampMs: number;
  mediaRevision: number;
  hostOnlyControl: boolean;
  mediaTitle: string | null;
  screenShareActive: boolean;
  screenHostPeerId: string | null;
}

export interface Participant {
  id: string;
  displayName: string;
  role: AuthRole;
  pingMs: number | null;
  driftMs: number | null;
  syncStatus: SyncStatus;
}

export interface StreamTelemetry {
  width: number;
  height: number;
  fps: number;
  bitrateMbps: number;
  rttMs: number | null;
}

export interface VideoStreamInfo {
  codec: string;
  width: number;
  height: number;
  fps: number;
  transcoding: boolean;
  videoEncoder: string;
}

export interface AudioTrackInfo {
  index: number;
  streamIndex: number;
  codec: string;
  language: string;
  title: string;
  channels: number;
}

export interface SubtitleTrackInfo {
  id: string;
  source: 'embedded' | 'external';
  index?: number;
  language: string;
  title: string;
  url: string;
}

export interface MediaInfo {
  fileName: string;
  duration: number;
  revision: number;
  hlsStartOffset: number;
  hlsGeneration: number;
  video: VideoStreamInfo;
  audioTracks: AudioTrackInfo[];
  subtitles: SubtitleTrackInfo[];
}

export type CinemaTransport = 'mpv' | 'hls';

export type TunnelStatus =
  | { state: 'stopped' }
  | { state: 'starting' }
  | { state: 'active'; url: string }
  | { state: 'error'; message: string };

export type ServerWsMessage =
  | {
      type: 'welcome';
      peerId: string;
      role: AuthRole;
      streamToken: string;
      state: RoomState;
      participants: Participant[];
    }
  | { type: 'room_state'; state: RoomState }
  | { type: 'participants'; participants: Participant[] }
  | { type: 'pong'; clientTimeMs: number; serverTimeMs: number }
  | { type: 'webrtc_join_stream'; fromPeerId: string }
  | { type: 'webrtc_offer'; fromPeerId: string; sdp: RTCSessionDescriptionInit }
  | { type: 'webrtc_answer'; fromPeerId: string; sdp: RTCSessionDescriptionInit }
  | { type: 'webrtc_ice'; fromPeerId: string; candidate: RTCIceCandidateInit }
  | { type: 'error'; code: string; message: string };
