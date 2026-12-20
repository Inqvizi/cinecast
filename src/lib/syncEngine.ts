import type { RoomState, SyncStatus } from '../types/protocol';

export interface ClockSample {
  rttMs: number;
  offsetMs: number;
}

export interface SyncDecision {
  status: SyncStatus;
  driftSec: number;
  targetTimeSec: number;
  playbackRate: number;
  shouldSeek: boolean;
  shouldPlay: boolean;
}

/**
 * NTP-style clock offset tracker.
 * Runs 3 quick ping/pong exchanges on connect, chooses the lowest-RTT sample,
 * and refreshes periodically every 30s.
 */
export class ClockSyncTracker {
  private samples: ClockSample[] = [];
  private offsetMs = 0;
  private bestRttMs: number | null = null;

  public reset(): void {
    this.samples = [];
    this.offsetMs = 0;
    this.bestRttMs = null;
  }

  public recordPong(clientSendMs: number, serverTimeMs: number, clientReceiveMs: number): void {
    const rttMs = Math.max(0, clientReceiveMs - clientSendMs);
    const midpointMs = clientSendMs + rttMs / 2;
    const offsetMs = serverTimeMs - midpointMs;

    this.samples.push({ rttMs, offsetMs });
    if (this.samples.length > 6) {
      this.samples.shift();
    }

    const best = this.samples.reduce((min, cur) => (cur.rttMs < min.rttMs ? cur : min));
    this.offsetMs = best.offsetMs;
    this.bestRttMs = Math.round(best.rttMs);
  }

  public getEstimatedServerNowMs(): number {
    return Date.now() + this.offsetMs;
  }

  public getPingMs(): number | null {
    return this.bestRttMs;
  }

  public projectMediaTime(state: RoomState): number {
    if (!state.isPlaying) {
      return Math.max(0, state.mediaTime);
    }
    const elapsedSec = Math.max(0, (this.getEstimatedServerNowMs() - state.serverTimestampMs) / 1000);
    return Math.max(0, state.mediaTime + elapsedSec);
  }
}

/**
 * Drift policy from AGENTS.md:
 * - |drift| < 0.3s -> synced (playbackRate = 1.0)
 * - 0.3s <= |drift| <= 1.5s -> soft sync (0.95x or 1.05x)
 * - |drift| > 1.5s -> hard seek
 */
export function computeSyncDecision(
  localTimeSec: number,
  state: RoomState,
  clock: ClockSyncTracker,
  buffering: boolean
): SyncDecision {
  const targetTimeSec = clock.projectMediaTime(state);
  const driftSec = localTimeSec - targetTimeSec;
  const absDrift = Math.abs(driftSec);

  if (buffering) {
    return {
      status: 'buffering',
      driftSec,
      targetTimeSec,
      playbackRate: 1.0,
      shouldSeek: false,
      shouldPlay: state.isPlaying,
    };
  }

  if (!state.isPlaying) {
    return {
      status: absDrift > 0.3 ? 'drift' : 'synced',
      driftSec,
      targetTimeSec,
      playbackRate: 1.0,
      shouldSeek: absDrift > 0.3,
      shouldPlay: false,
    };
  }

  if (absDrift < 0.3) {
    return {
      status: 'synced',
      driftSec,
      targetTimeSec,
      playbackRate: 1.0,
      shouldSeek: false,
      shouldPlay: true,
    };
  }

  if (absDrift <= 1.5) {
    // If local player is ahead of server (drift > 0), slow down to 0.95x; if behind, speed up to 1.05x.
    return {
      status: 'soft_sync',
      driftSec,
      targetTimeSec,
      playbackRate: driftSec > 0 ? 0.95 : 1.05,
      shouldSeek: false,
      shouldPlay: true,
    };
  }

  return {
    status: 'drift',
    driftSec,
    targetTimeSec,
    playbackRate: 1.0,
    shouldSeek: true,
    shouldPlay: true,
  };
}
