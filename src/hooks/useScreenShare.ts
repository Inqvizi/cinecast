import { useCallback, useEffect, useRef, useState } from 'react';
import {
  startScreenCapture,
  WebRtcMeshManager,
  type ContentHint,
  type ScreenResolution,
} from '../lib/webrtcMesh';
import type { AuthRole, RoomState, ServerWsMessage, StreamTelemetry } from '../types/protocol';

interface UseScreenShareOptions {
  authenticated: boolean;
  role: AuthRole;
  peerId: string | null;
  roomState: RoomState;
  sendSignal: (payload: Record<string, unknown>) => void;
  sendScreenShareState: (active: boolean) => void;
  subscribeSignals: (handler: (msg: ServerWsMessage) => void) => () => void;
}

export function useScreenShare({
  authenticated,
  role,
  peerId,
  roomState,
  sendSignal,
  sendScreenShareState,
  subscribeSignals,
}: UseScreenShareOptions) {
  const [resolution, setResolution] = useState<ScreenResolution>('1080p');
  const [contentHint, setContentHint] = useState<ContentHint>('motion');
  const [maxBitrateMbps, setMaxBitrateMbps] = useState<number>(10);
  const [localStream, setLocalStream] = useState<MediaStream | null>(null);
  const [remoteStream, setRemoteStream] = useState<MediaStream | null>(null);
  const [telemetry, setTelemetry] = useState<StreamTelemetry | null>(null);

  const meshRef = useRef<WebRtcMeshManager | null>(null);
  const sendSignalRef = useRef(sendSignal);
  sendSignalRef.current = sendSignal;
  const joinedHostRef = useRef<string | null>(null);

  useEffect(() => {
    const mesh = new WebRtcMeshManager({
      sendSignal: (payload) => sendSignalRef.current(payload),
      onRemoteStream: setRemoteStream,
      onTelemetry: setTelemetry,
    });
    meshRef.current = mesh;

    const unsubscribe = subscribeSignals((msg) => {
      switch (msg.type) {
        case 'webrtc_join_stream':
          void mesh.handleJoinRequest(msg.fromPeerId);
          break;
        case 'webrtc_offer':
          void mesh.handleOffer(msg.fromPeerId, msg.sdp);
          break;
        case 'webrtc_answer':
          void mesh.handleAnswer(msg.fromPeerId, msg.sdp);
          break;
        case 'webrtc_ice':
          void mesh.handleIce(msg.fromPeerId, msg.candidate);
          break;
      }
    });

    return () => {
      unsubscribe();
      mesh.closeAll();
      meshRef.current = null;
    };
  }, [subscribeSignals]);

  // Viewer automatically joins when host screen share becomes active.
  useEffect(() => {
    if (!authenticated || role === 'host') return;
    const hostPeerId = roomState.screenHostPeerId;
    if (roomState.screenShareActive && hostPeerId && hostPeerId !== peerId) {
      if (joinedHostRef.current !== hostPeerId) {
        joinedHostRef.current = hostPeerId;
        meshRef.current?.joinStream(hostPeerId);
      }
    } else if (!roomState.screenShareActive && joinedHostRef.current) {
      joinedHostRef.current = null;
      meshRef.current?.closeAll();
      setTelemetry(null);
    }
  }, [authenticated, role, peerId, roomState.screenShareActive, roomState.screenHostPeerId]);

  const stopSharing = useCallback(() => {
    setLocalStream((prev) => {
      prev?.getTracks().forEach((t) => t.stop());
      return null;
    });
    meshRef.current?.setLocalStream(null);
    sendScreenShareState(false);
    setTelemetry(null);
  }, [sendScreenShareState]);

  const startSharing = useCallback(async () => {
    try {
      const stream = await startScreenCapture({ resolution, contentHint, maxBitrateMbps });
      const videoTrack = stream.getVideoTracks()[0];
      if (videoTrack) {
        videoTrack.onended = () => {
          stopSharing();
        };
      }
      setLocalStream(stream);
      meshRef.current?.setLocalStream(stream, { resolution, contentHint, maxBitrateMbps });
      sendScreenShareState(true);
    } catch {
      // User cancelled screen picker or permission denied.
    }
  }, [resolution, contentHint, maxBitrateMbps, sendScreenShareState, stopSharing]);

  const handleBitrateChange = useCallback((mbps: number) => {
    setMaxBitrateMbps(mbps);
    void meshRef.current?.updateBitrate(mbps);
  }, []);

  const handleContentHintChange = useCallback((hint: ContentHint) => {
    setContentHint(hint);
    meshRef.current?.updateContentHint(hint);
  }, []);

  return {
    isSharing: localStream !== null,
    activeStream: role === 'host' ? localStream : remoteStream,
    resolution,
    setResolution,
    contentHint,
    setContentHint: handleContentHintChange,
    maxBitrateMbps,
    setMaxBitrateMbps: handleBitrateChange,
    telemetry,
    startSharing,
    stopSharing,
  };
}
