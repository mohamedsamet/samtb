// Thin wrapper around the Rust mpv backend (see src-tauri/src/mpv.rs).
//
// Playback is rendered by mpv in its own window; this module exposes the IPC
// commands and folds mpv's property-change events into a plain state object
// the Svelte UI can render.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export const MPV_EVENT = 'mpv-event';

export interface MpvAvailability {
  available: boolean;
  binary: string;
  version: string;
  source: string;
}

export interface MpvStartInfo {
  binary: string;
  pid: number;
  socket: string;
  log: string;
}

export interface MpvEvent {
  event: string;
  name?: string;
  data?: unknown;
  generation?: number;
  reason?: string;
}

export interface MpvRuntimeState {
  active: boolean;
  starting: boolean;
  exited: boolean;
  paused: boolean;
  eof: boolean;
  idle: boolean;
  pausedForCache: boolean;
  timePos: number;
  duration: number;
  volume: number;
  mute: boolean;
  fullscreen: boolean;
  ontop: boolean;
  mediaTitle: string;
  videoCodec: string;
  videoWidth: number;
  videoHeight: number;
  audioCodec: string;
  audioChannels: number;
  demuxerCacheTime: number;
  demuxerCacheState: unknown;
  demuxerViaNetwork: boolean;
  path: string;
  resolution: 'sd' | 'hd' | 'fhd' | 'sqhd' | '4k';
}

export function emptyMpvState(): MpvRuntimeState {
  return {
    active: false,
    starting: false,
    exited: false,
    paused: false,
    eof: false,
    idle: true,
    pausedForCache: false,
    timePos: 0,
    duration: 0,
    volume: 100,
    mute: false,
    fullscreen: false,
    ontop: false,
    mediaTitle: '',
    videoCodec: '',
    videoWidth: 0,
    videoHeight: 0,
    audioCodec: '',
    audioChannels: 0,
    demuxerCacheTime: 0,
    demuxerCacheState: null,
    demuxerViaNetwork: false,
    path: '',
    resolution: 'sd',
  };
}

export async function mpvAvailable(): Promise<MpvAvailability> {
  return invoke<MpvAvailability>('mpv_available');
}

export async function mpvStart(
  url: string,
  title: string,
  options: { startTime?: number; fullscreen?: boolean } = {},
): Promise<MpvStartInfo> {
  return invoke<MpvStartInfo>('mpv_start', {
    url,
    title,
    startTime: options.startTime ?? null,
    fullscreen: options.fullscreen ?? null,
  });
}

export async function mpvStop(): Promise<void> {
  return invoke('mpv_stop');
}

export interface EmbedRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/// Position the embedded video window over the player container and return
/// the X11 window ID for mpv's --wid option. Empty string on non-X11 systems.
export async function embedPrepare(rect: EmbedRect): Promise<string> {
  return invoke<string>('embed_prepare', { rect });
}

export async function embedReposition(rect: EmbedRect): Promise<void> {
  return invoke('embed_reposition', { rect });
}

export async function embedHide(): Promise<void> {
  return invoke('embed_hide');
}

/// Toggle fullscreen for the embedded video window (X11). mpv's own
/// fullscreen property cannot work with --wid.
export async function embedFullscreen(enabled: boolean): Promise<void> {
  return invoke('embed_fullscreen', { enabled });
}

export async function mpvCommand(
  args: Array<string | number | boolean>,
): Promise<unknown> {
  return invoke('mpv_command', { args });
}

export async function mpvGetProperty(name: string): Promise<unknown> {
  return invoke('mpv_get_property', { name });
}

export async function mpvSetProperty(name: string, value: unknown): Promise<void> {
  return invoke('mpv_set_property', { name, value });
}

export async function listenMpvEvents(
  handler: (event: MpvEvent) => void,
): Promise<UnlistenFn> {
  return listen<MpvEvent>(MPV_EVENT, (event) => handler(event.payload));
}

function asNumber(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function asString(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function asBoolean(value: unknown): boolean {
  return value === true;
}

/** Fold one mpv IPC message into the runtime state. */
export function reduceMpvEvent(
  state: MpvRuntimeState,
  event: MpvEvent,
): MpvRuntimeState {
  switch (event.event) {
    case 'mpv-exited':
      return { ...state, active: false, starting: false, exited: true, idle: true };
    case 'start-file':
      return { ...state, active: true, starting: true, exited: false, eof: false };
    case 'file-loaded':
      return { ...state, active: true, starting: false, exited: false, eof: false, idle: false };
    case 'end-file':
      return { ...state, eof: true, paused: true };
    case 'property-change':
      return reduceProperty(state, event.name ?? '', event.data);
    default:
      return state;
  }
}

function reduceProperty(
  state: MpvRuntimeState,
  name: string,
  data: unknown,
): MpvRuntimeState {
  switch (name) {
    case 'time-pos':
      return { ...state, timePos: asNumber(data) };
    case 'duration':
      return { ...state, duration: asNumber(data) };
    case 'pause':
      return { ...state, paused: asBoolean(data) };
    case 'volume':
      return { ...state, volume: asNumber(data) };
    case 'mute':
      return { ...state, mute: asBoolean(data) };
    case 'fullscreen':
      return { ...state, fullscreen: asBoolean(data) };
    case 'ontop':
      return { ...state, ontop: asBoolean(data) };
    case 'idle-active':
      return { ...state, idle: asBoolean(data) };
    case 'eof-reached':
      return { ...state, eof: asBoolean(data) };
    case 'media-title':
      return { ...state, mediaTitle: asString(data) };
    case 'video-format':
      return { ...state, videoCodec: asString(data) };
    case 'video-params': {
      const params = (data ?? {}) as Record<string, unknown>;
      // mpv video-params uses 'w'/'h' for encoded size, 'dw'/'dh' for display size
      const width = asNumber(params.w ?? params.dw);
      const height = asNumber(params.h ?? params.dh);
      // Ignore empty/zero updates - mpv can emit null/zeroed video-params during transitions
      if (height <= 0) {
        return state;
      }
      // Standard resolution thresholds:
      // SD: < 720, HD: 720-1079 (720p), FHD: 1080-1439 (1080p), 1.5K: 1440-2159 (1440p), 4K: >= 2160 (2160p)
      const resolution = height >= 2160 ? '4k' : height >= 1440 ? 'sqhd' : height >= 1080 ? 'fhd' : height >= 720 ? 'hd' : 'sd';
      return {
        ...state,
        videoWidth: width,
        videoHeight: height,
        resolution,
      };
    }
    case 'width':
    case 'dwidth': {
      const w = asNumber(data);
      if (w <= 0) return state;
      return { ...state, videoWidth: w };
    }
    case 'height':
    case 'dheight': {
      const h = asNumber(data);
      if (h <= 0) return state;
      const resolution = h >= 2160 ? '4k' : h >= 1440 ? 'sqhd' : h >= 1080 ? 'fhd' : h >= 720 ? 'hd' : 'sd';
      return { ...state, videoHeight: h, resolution };
    }
    case 'audio-codec-name':
      return { ...state, audioCodec: asString(data) };
    case 'audio-params': {
      const params = (data ?? {}) as Record<string, unknown>;
      return {
        ...state,
        audioChannels: asNumber(params['channel-count'] ?? params.channels),
      };
    }
    case 'paused-for-cache':
      return { ...state, pausedForCache: asBoolean(data) };
    case 'demuxer-cache-time':
      return { ...state, demuxerCacheTime: asNumber(data) };
    case 'demuxer-cache-state':
      return { ...state, demuxerCacheState: data };
    case 'demuxer-via-network':
      return { ...state, demuxerViaNetwork: asBoolean(data) };
    case 'path':
      return { ...state, path: asString(data) };
    default:
      return state;
  }
}
