import type { StreamTelemetry } from '../types/protocol';

export type ScreenResolution = '1080p' | '1440p';
export type ContentHint = 'motion' | 'detail';

export interface ScreenShareOptions {
  resolution: ScreenResolution;
  contentHint: ContentHint;
  maxBitrateMbps: number; // 8 - 12 Mbps
}

const ICE_SERVERS: RTCIceServer[] = [
  { urls: 'stun:stun.l.google.com:19302' },
  { urls: 'stun:stun1.l.google.com:19302' },
  { urls: 'stun:stun.cloudflare.com:3478' },
];

export async function startScreenCapture(options: ScreenShareOptions): Promise<MediaStream> {
  const height = options.resolution === '1440p' ? 1440 : 1080;
  const width = options.resolution === '1440p' ? 2560 : 1920;

  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getDisplayMedia({
      video: {
        width: { ideal: width },
        height: { ideal: height },
        frameRate: { ideal: 60, max: 60 },
      },
      audio: {
        echoCancellation: false,
        noiseSuppression: false,
        autoGainControl: false,
        channelCount: 2,
        sampleRate: 48000,
      },
    });
  } catch (err) {
    // Fallback for browsers (e.g. Firefox or specific window capture sources) that reject
    // strict audio constraints while still supporting screen sharing.
    const name = err instanceof Error ? err.name : '';
    if (name === 'NotAllowedError' || name === 'AbortError') {
      throw err;
    }
    stream = await navigator.mediaDevices.getDisplayMedia({
      video: {
        width: { ideal: width },
        height: { ideal: height },
        frameRate: { ideal: 60 },
      },
      audio: true,
    });
  }

  const videoTrack = stream.getVideoTracks()[0];
  if (videoTrack && 'contentHint' in videoTrack) {
    videoTrack.contentHint = options.contentHint;
  }

  return stream;
}

/**
 * Prioritize H.264 video codecs so Chromium/WebView2 uses GPU hardware encoding
 * (NVENC/QSV/AMF) instead of CPU-bound VP8/VP9 software encoding.
 */
export function preferH264Codec(pc: RTCPeerConnection): void {
  if (typeof RTCRtpSender === 'undefined' || !RTCRtpSender.getCapabilities) {
    return;
  }
  const caps = RTCRtpSender.getCapabilities('video');
  if (!caps?.codecs?.length) {
    return;
  }
  const h264 = caps.codecs.filter((c) => c.mimeType.toLowerCase() === 'video/h264');
  const others = caps.codecs.filter((c) => c.mimeType.toLowerCase() !== 'video/h264');
  if (h264.length === 0) {
    return;
  }
  for (const transceiver of pc.getTransceivers()) {
    if (transceiver.sender.track?.kind === 'video' && 'setCodecPreferences' in transceiver) {
      try {
        transceiver.setCodecPreferences([...h264, ...others]);
      } catch {
        // Ignore unsupported codec preference combinations.
      }
    }
  }
}

/**
 * Tune Opus SDP for high-quality stereo game/media audio.
 */
export function mungeOpusSdp(sdp: string): string {
  const lines = sdp.split(/\r?\n/);
  const opusPayloadTypes = new Set<string>();

  for (const line of lines) {
    const match = /^a=rtpmap:(\d+)\s+opus\/48000\/2/i.exec(line);
    if (match) {
      opusPayloadTypes.add(match[1]);
    }
  }

  if (opusPayloadTypes.size === 0) {
    return sdp;
  }

  const out = lines.map((line) => {
    const fmtp = /^a=fmtp:(\d+)\s+(.*)$/i.exec(line);
    if (!fmtp || !opusPayloadTypes.has(fmtp[1])) {
      return line;
    }
    const pt = fmtp[1];
    let params = fmtp[2];
    const desired: Record<string, string> = {
      stereo: '1',
      'sprop-stereo': '1',
      maxaveragebitrate: '192000',
      cbr: '0',
    };
    for (const [k, v] of Object.entries(desired)) {
      const re = new RegExp(`(?:^|;)\\s*${k}=[^;]*`, 'i');
      if (re.test(params)) {
        params = params.replace(re, (m) => (m.startsWith(';') ? `;${k}=${v}` : `${k}=${v}`));
      } else {
        params = `${params};${k}=${v}`;
      }
    }
    return `a=fmtp:${pt} ${params}`;
  });

  return out.join('\r\n');
}

export async function applyVideoEncoding(
  pc: RTCPeerConnection,
  maxBitrateMbps: number
): Promise<void> {
  const clampedBps = Math.round(Math.min(12, Math.max(2, maxBitrateMbps)) * 1_000_000);
  const sender = pc.getSenders().find((s) => s.track?.kind === 'video');
  if (!sender) return;

  const params = sender.getParameters();
  if (!params.encodings || params.encodings.length === 0) {
    params.encodings = [{}];
  }
  params.encodings[0].maxBitrate = clampedBps;
  params.encodings[0].maxFramerate = 60;
  params.encodings[0].priority = 'high';
  params.encodings[0].networkPriority = 'high';
  params.degradationPreference = 'maintain-framerate';

  try {
    await sender.setParameters(params);
  } catch {
    // Some browsers reject optional fields dynamically; keep stream alive.
  }
}

export interface MeshCallbacks {
  sendSignal: (payload: Record<string, unknown>) => void;
  onRemoteStream: (stream: MediaStream | null) => void;
  onTelemetry: (telemetry: StreamTelemetry | null) => void;
}

/**
 * WebRTC P2P Mesh manager:
 * - Host maintains one RTCPeerConnection per connected viewer.
 * - Viewer maintains one RTCPeerConnection toward the active host peer.
 */
export class WebRtcMeshManager {
  private peers = new Map<string, RTCPeerConnection>();
  private pendingIce = new Map<string, RTCIceCandidateInit[]>();
  private localStream: MediaStream | null = null;
  private maxBitrateMbps = 10;
  private statsTimer: number | null = null;
  private lastBytes = new Map<string, { bytes: number; timestampMs: number }>();
  private callbacks: MeshCallbacks;

  constructor(callbacks: MeshCallbacks) {
    this.callbacks = callbacks;
  }

  public setLocalStream(stream: MediaStream | null, options?: ScreenShareOptions): void {
    this.localStream = stream;
    if (options) {
      this.maxBitrateMbps = options.maxBitrateMbps;
    }

    if (!stream) {
      this.closeAll();
      this.callbacks.onTelemetry(null);
      return;
    }

    this.startStatsLoop('outbound');
  }

  public async updateBitrate(maxBitrateMbps: number): Promise<void> {
    this.maxBitrateMbps = maxBitrateMbps;
    await Promise.all(
      Array.from(this.peers.values()).map((pc) => applyVideoEncoding(pc, maxBitrateMbps))
    );
  }

  public updateContentHint(hint: ContentHint): void {
    const videoTrack = this.localStream?.getVideoTracks()[0];
    if (videoTrack && 'contentHint' in videoTrack) {
      videoTrack.contentHint = hint;
    }
  }

  public joinStream(hostPeerId: string): void {
    this.callbacks.sendSignal({
      type: 'webrtc_join_stream',
      targetPeerId: hostPeerId,
    });
  }

  public async handleJoinRequest(viewerPeerId: string): Promise<void> {
    if (!this.localStream) return;

    this.closePeer(viewerPeerId);
    const pc = this.createPeer(viewerPeerId);

    for (const track of this.localStream.getTracks()) {
      pc.addTrack(track, this.localStream);
    }

    preferH264Codec(pc);
    await applyVideoEncoding(pc, this.maxBitrateMbps);
    const offer = await pc.createOffer();
    const tunedOffer: RTCSessionDescriptionInit = {
      type: offer.type,
      sdp: offer.sdp ? mungeOpusSdp(offer.sdp) : offer.sdp,
    };
    await pc.setLocalDescription(tunedOffer);

    this.callbacks.sendSignal({
      type: 'webrtc_offer',
      targetPeerId: viewerPeerId,
      sdp: pc.localDescription,
    });
  }

  public async handleOffer(fromPeerId: string, sdp: RTCSessionDescriptionInit): Promise<void> {
    this.closePeer(fromPeerId);
    const pc = this.createPeer(fromPeerId);

    pc.ontrack = (event) => {
      const [stream] = event.streams;
      if (stream) {
        this.callbacks.onRemoteStream(stream);
        this.startStatsLoop('inbound');
      }
    };

    await pc.setRemoteDescription(new RTCSessionDescription(sdp));
    await this.flushPendingIce(fromPeerId, pc);
    const answer = await pc.createAnswer();
    const tunedAnswer: RTCSessionDescriptionInit = {
      type: answer.type,
      sdp: answer.sdp ? mungeOpusSdp(answer.sdp) : answer.sdp,
    };
    await pc.setLocalDescription(tunedAnswer);

    this.callbacks.sendSignal({
      type: 'webrtc_answer',
      targetPeerId: fromPeerId,
      sdp: pc.localDescription,
    });
  }

  public async handleAnswer(fromPeerId: string, sdp: RTCSessionDescriptionInit): Promise<void> {
    const pc = this.peers.get(fromPeerId);
    if (!pc) return;
    await pc.setRemoteDescription(new RTCSessionDescription(sdp));
    await this.flushPendingIce(fromPeerId, pc);
    await applyVideoEncoding(pc, this.maxBitrateMbps);
  }

  public async handleIce(fromPeerId: string, candidate: RTCIceCandidateInit): Promise<void> {
    const pc = this.peers.get(fromPeerId);
    if (!pc || !pc.remoteDescription) {
      const queue = this.pendingIce.get(fromPeerId) ?? [];
      queue.push(candidate);
      this.pendingIce.set(fromPeerId, queue);
      return;
    }
    try {
      await pc.addIceCandidate(new RTCIceCandidate(candidate));
    } catch {
      // Ignore stale ICE candidates.
    }
  }

  private async flushPendingIce(peerId: string, pc: RTCPeerConnection): Promise<void> {
    const queue = this.pendingIce.get(peerId);
    if (!queue || queue.length === 0) return;
    this.pendingIce.delete(peerId);
    for (const candidate of queue) {
      try {
        await pc.addIceCandidate(new RTCIceCandidate(candidate));
      } catch {
        // Ignore stale ICE candidates.
      }
    }
  }

  public closePeer(peerId: string): void {
    const existing = this.peers.get(peerId);
    if (existing) {
      existing.close();
      this.peers.delete(peerId);
      this.lastBytes.delete(peerId);
    }
    this.pendingIce.delete(peerId);
  }

  public closeAll(): void {
    for (const pc of this.peers.values()) {
      pc.close();
    }
    this.peers.clear();
    this.pendingIce.clear();
    this.lastBytes.clear();
    this.stopStatsLoop();
    this.callbacks.onRemoteStream(null);
  }

  private createPeer(peerId: string): RTCPeerConnection {
    const pc = new RTCPeerConnection({ iceServers: ICE_SERVERS });
    this.peers.set(peerId, pc);

    pc.onicecandidate = (event) => {
      if (event.candidate) {
        this.callbacks.sendSignal({
          type: 'webrtc_ice',
          targetPeerId: peerId,
          candidate: event.candidate.toJSON(),
        });
      }
    };

    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'failed' || pc.connectionState === 'closed') {
        this.closePeer(peerId);
      }
    };

    return pc;
  }

  private startStatsLoop(direction: 'inbound' | 'outbound'): void {
    this.stopStatsLoop();
    this.statsTimer = window.setInterval(() => {
      void this.pollStats(direction);
    }, 1000);
  }

  private stopStatsLoop(): void {
    if (this.statsTimer !== null) {
      window.clearInterval(this.statsTimer);
      this.statsTimer = null;
    }
  }

  private async pollStats(direction: 'inbound' | 'outbound'): Promise<void> {
    if (direction === 'outbound' && this.peers.size === 0 && this.localStream) {
      const settings = this.localStream.getVideoTracks()[0]?.getSettings();
      if (settings) {
        this.callbacks.onTelemetry({
          width: settings.width ?? 0,
          height: settings.height ?? 0,
          fps: settings.frameRate ?? 60,
          bitrateMbps: this.maxBitrateMbps,
          rttMs: null,
        });
      }
      return;
    }

    const firstEntry = this.peers.entries().next().value as
      | [string, RTCPeerConnection]
      | undefined;
    if (!firstEntry) return;

    const [peerId, pc] = firstEntry;
    const report = await pc.getStats();

    let width = 0;
    let height = 0;
    let fps = 0;
    let bytes = 0;
    let timestampMs = 0;
    let rttMs: number | null = null;

    report.forEach((stat) => {
      if (direction === 'outbound' && stat.type === 'outbound-rtp' && stat.kind === 'video') {
        width = Number(stat.frameWidth ?? width);
        height = Number(stat.frameHeight ?? height);
        fps = Number(stat.framesPerSecond ?? fps);
        bytes = Number(stat.bytesSent ?? bytes);
        timestampMs = Number(stat.timestamp ?? timestampMs);
      } else if (direction === 'inbound' && stat.type === 'inbound-rtp' && stat.kind === 'video') {
        width = Number(stat.frameWidth ?? width);
        height = Number(stat.frameHeight ?? height);
        fps = Number(stat.framesPerSecond ?? fps);
        bytes = Number(stat.bytesReceived ?? bytes);
        timestampMs = Number(stat.timestamp ?? timestampMs);
      } else if (stat.type === 'candidate-pair' && stat.state === 'succeeded') {
        if (typeof stat.currentRoundTripTime === 'number') {
          rttMs = Math.round(stat.currentRoundTripTime * 1000);
        }
      }
    });

    const prev = this.lastBytes.get(peerId);
    let bitrateMbps = 0;
    if (prev && timestampMs > prev.timestampMs && bytes >= prev.bytes) {
      const deltaBits = (bytes - prev.bytes) * 8;
      const deltaSec = (timestampMs - prev.timestampMs) / 1000;
      bitrateMbps = deltaBits / deltaSec / 1_000_000;
    }
    if (timestampMs > 0) {
      this.lastBytes.set(peerId, { bytes, timestampMs });
    }

    if (width > 0 || height > 0) {
      this.callbacks.onTelemetry({ width, height, fps, bitrateMbps, rttMs });
    }
  }
}
