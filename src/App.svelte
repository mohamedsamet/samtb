<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import Hls from 'hls.js';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import {
    emptyMpvState,
    listenMpvEvents,
    mpvAvailable,
    mpvCommand,
    mpvGetProperty,
    mpvStart,
    mpvStop,
    embedPrepare,
    embedReposition,
    embedHide,
    embedFullscreen,
    reduceMpvEvent,
    type MpvAvailability,
    type MpvEvent,
    type MpvRuntimeState,
    type EmbedRect,
  } from './lib/mpv';
  import ThemeSelector from './lib/ThemeSelector.svelte';
  import { themeStore } from './lib/themeStore';
  
  // Types
  interface ServerConfig {
    url: string;
    username: string;
    password: string;
  }
  
  interface Favorite {
    stream_id: number;
    name: string;
    stream_icon?: string;
  }
  
  interface Category {
    category_id: string;
    category_name: string;
    parent_id?: string;
  }
  
  interface Stream {
    num: number;
    name: string;
    stream_type: string;
    stream_id: number;
    stream_icon?: string;
    epg_channel_id?: string;
    added: string;
    category_id: string;
    custom_sid?: string;
    tv_archive?: number;
    direct_source?: string;
    tv_archive_duration?: number;
  }
  
  interface VodStream {
    num: number;
    name: string;
    stream_type: string;
    stream_id: number;
    stream_icon?: string;
    rating?: string;
    rating_5based?: number;
    added: string;
    category_id: string;
    container_extension: string;
    custom_sid?: string;
    direct_source?: string;
  }
  
  interface SeriesStream {
    num: number;
    name: string;
    series_id: number;
    cover?: string;
    plot?: string;
    cast?: string;
    director?: string;
    genre?: string;
    release_date?: string;
    last_modified: string;
    category_id: string;
  }
  
  interface Episode {
    id: number;
    title: string;
    season: number;
    episode_num: number;
    released: string;
    duration: string;
    container_extension: string;
    custom_sid?: string;
    stream_id: number;
  }
  
  interface SeriesInfo {
    info: SeriesStream;
    episodes: Record<string, Episode[]>;
  }

  // Result of the backend ffprobe pass. Field names match the Rust struct.
  interface StreamInfo {
    has_video: boolean;
    has_audio: boolean;
    video_codec: string;
    video_profile: string;
    width: number;
    height: number;
    pix_fmt: string;
    fps: string;
    color_transfer: string;
    color_primaries: string;
    audio_codec: string;
    audio_profile: string;
    audio_channels: number;
    audio_sample_rate: number;
  }

  // Daily catalog snapshot / diff types (mirror src-tauri/src/catalog.rs)
  interface CatalogCounts {
    channels: number;
    movies: number;
    series: number;
  }

  interface CatalogDiffItem {
    id: number;
    name: string;
    category: string;
    provider_date: string;
    detected_at: string;
  }

  interface KindDiff {
    added: CatalogDiffItem[];
    dropped: CatalogDiffItem[];
  }

  interface DataDiffReport {
    date: string;
    previous_date: string;
    checked_at: string;
    baseline: boolean;
    totals: CatalogCounts;
    channels: KindDiff;
    movies: KindDiff;
    series: KindDiff;
  }

  interface CatalogView {
    reports: DataDiffReport[];
    last_refresh: string;
    totals: CatalogCounts;
    total_changes: number;
  }

  type DataDiffTab = 'channels' | 'movies' | 'series';

  // Sports fixtures scraped from LiveOnSat (mirror schedule.rs). Football and
  // NBA share the page template, the parser and this whole view.
  interface ScheduleChannel {
    name: string;
    /** The site's own classification: free-to-air, pay TV or IPTV/cable. */
    kind: 'free' | 'pay' | 'iptv' | 'other';
    /** Channel website, empty when LiveOnSat has none to link. */
    url: string;
  }

  interface Fixture {
    competition: string;
    home: string;
    away: string;
    /** Kick-off as Unix seconds (UTC). */
    timestamp: number;
    channels: ScheduleChannel[];
  }

  interface FixtureSchedule {
    fixtures: Fixture[];
    source_updated: string;
  }

  // A probable hit of the diffuser matcher: one of our own live channels that
  // likely carries the LiveOnSat channel. `quality` is the best tier found in
  // the channel name (`fhd` first when several feeds tie).
  interface ChannelMatch {
    stream_id: number;
    name: string;
    stream_icon?: string | null;
    /** Confidence in 0..1, best first. */
    score: number;
    quality: string;
  }

  interface FixtureGroup {
    competition: string;
    fixtures: Fixture[];
  }

  // One renderable block of the view: either the live section pinned to the
  // top, or a competition group below the separator.
  interface FixtureSection {
    live: boolean;
    competition: string;
    fixtures: Fixture[];
  }

  // Sports sharing the LiveOnSat fixture view. Each has its own schedule feed
  // and live window; the rendering, the modal and the diffuser matcher are
  // identical for all of them.
  type FixtureSport = 'football' | 'nba';

  interface FixtureSportConfig {
    /** Tauri command returning this sport's schedule. */
    command: string;
    /** How many days past today to show (0 = the page already covers today). */
    daysAhead: number;
    /** How long after the start time a match still counts as live. */
    liveWindowSeconds: number;
    navLabel: string;
    navTitle: string;
    /** Prefix for load failures, e.g. "Failed to load NBA games". */
    errorLabel: string;
    emptyMessage: string;
    /** Match diffusers for every listed game (NBA) instead of live ones only.
     *  Upcoming football fixtures keep the website links, as before. */
    matchUpcoming: boolean;
  }

  const FIXTURE_SPORTS: Record<FixtureSport, FixtureSportConfig> = {
    football: {
      command: 'get_today_football',
      daysAhead: 0,
      // 90 minutes of regulation plus half-time and stoppage time, rounded up.
      liveWindowSeconds: 2 * 60 * 60,
      navLabel: 'Live Football',
      navTitle: "Today's football fixtures and kick-off times",
      errorLabel: "Failed to load today's matches",
      emptyMessage: 'No football matches are scheduled for today.',
      matchUpcoming: false,
    },
    nba: {
      command: 'get_nba_schedule',
      daysAhead: 1,
      // 48 minutes of play, timeouts and breaks: a game runs ~2.5 hours.
      liveWindowSeconds: 2.5 * 60 * 60,
      navLabel: 'NBA',
      navTitle: 'NBA games today and tomorrow',
      errorLabel: 'Failed to load NBA games',
      emptyMessage: 'No NBA games are scheduled for today or tomorrow.',
      matchUpcoming: true,
    },
  };

  interface FixtureFeed {
    schedule: FixtureSchedule;
    loading: boolean;
    error: string;
    loaded: boolean;
  }

  function emptyFeed(): FixtureFeed {
    return { schedule: { fixtures: [], source_updated: '' }, loading: false, error: '', loaded: false };
  }

  type PlaybackMode = 'native' | 'remux' | 'transcode';

  interface PlaybackDecision {
    mode: PlaybackMode;
    reason: string;
    maxHeight: number;
    hdrTonemap: boolean;
    warning: string;
  }
  
  // Tooltip state
  let tooltipVisible = false;
  let tooltipText = '';
  let tooltipTarget: HTMLElement | null = null;
  
  // Check if element's text is truncated (has ellipsis)
  function isTextTruncated(element: HTMLElement): boolean {
    return element.scrollWidth > element.clientWidth;
  }
  
  function showTooltip(text: string, target: HTMLElement) {
    // Find the name element inside the card to check if it's truncated
    const nameEl = target.querySelector('.stream-name, .series-name, .category-name') as HTMLElement;
    if (!nameEl || !isTextTruncated(nameEl)) {
      return; // Don't show tooltip if text fits
    }
    tooltipText = text;
    tooltipTarget = target;
    tooltipVisible = true;
  }
  function hideTooltip() {
    tooltipVisible = false;
    tooltipTarget = null;
  }

  // Svelte action for tooltip positioning
  function tooltipPosition(node: HTMLElement, target: HTMLElement) {
    function updatePosition() {
      if (!target) return;
      const rect = target.getBoundingClientRect();
      const nodeRect = node.getBoundingClientRect();
      const viewportWidth = window.innerWidth;
      const viewportHeight = window.innerHeight;
      
      // Position below the target, centered horizontally
      let left = rect.left + rect.width / 2 - nodeRect.width / 2;
      let top = rect.bottom + 8; // 8px gap below card
      
      // Keep within viewport horizontally
      if (left < 8) left = 8;
      if (left + nodeRect.width > viewportWidth - 8) {
        left = viewportWidth - nodeRect.width - 8;
      }
      
      // If not enough space below, position above
      if (top + nodeRect.height > viewportHeight - 8) {
        top = rect.top - nodeRect.height - 8;
      }
      
      // Keep within viewport vertically
      if (top < 8) {
        top = 8;
      }
      
      node.style.left = `${left}px`;
      node.style.top = `${top}px`;
    }
    
    updatePosition();
    window.addEventListener('resize', updatePosition);
    window.addEventListener('scroll', updatePosition);
    
    return {
      update(newTarget: HTMLElement) {
        target = newTarget;
        updatePosition();
      },
      destroy() {
        window.removeEventListener('resize', updatePosition);
        window.removeEventListener('scroll', updatePosition);
      }
    };
  }

  // State
  let appVersion = '';
  let serverConfig: ServerConfig | null = null;
  let showConfigModal = false;
  let showThemeSelector = false;
  let configForm = { url: '', username: '', password: '' };
  let configError = '';
  
  type ChannelListView = 'recent';
  let activeView: 'live' | 'vod' | 'series' | 'categories' | 'favorites' | 'dataDiff' | 'liveFootball' | 'liveNba' | ChannelListView | 'search' = 'categories';
  let activeCategory: 'live' | 'vod' | 'series' = 'live';

  // Daily catalog diff state. Reports are owned by the backend; the UI only
  // loads/displays them and asks the backend to refresh when needed.
  let catalogData: CatalogView = {
    reports: [],
    last_refresh: '',
    totals: { channels: 0, movies: 0, series: 0 },
    total_changes: 0
  };
  let dataDiffTab: DataDiffTab = 'channels';
  let selectedReportDate = '';
  let catalogLoading = false;
  let catalogRefreshing = false;
  let catalogError = '';
  let catalogTimer: ReturnType<typeof setInterval> | null = null;
  let catalogUnlisten: UnlistenFn | null = null;
  let catalogRetryTimer: ReturnType<typeof setTimeout> | null = null;
  let catalogRetryPending = false;
  // First automatic check runs one minute after launch; failed checks keep
  // retrying on this interval until one succeeds.
  const CATALOG_RETRY_DELAY_MS = 60 * 1000;

  // Sports fixtures from LiveOnSat, one feed per sport. Loaded lazily the
  // first time a view opens, then cached for the session (Refresh re-fetches).
  let feeds: Record<FixtureSport, FixtureFeed> = {
    football: emptyFeed(),
    nba: emptyFeed(),
  };
  // Wall clock driving the live badges. Kept ticking for the app's lifetime by
  // a single interval so the sidebar counts stay correct on every view.
  let now = Date.now();
  let fixtureClock: ReturnType<typeof setInterval> | null = null;
  // The fixture whose channel list is open in the modal, and the sport it
  // belongs to (the modal stays stable even if the view changes behind it).
  let selectedFixture: Fixture | null = null;
  let selectedSport: FixtureSport = 'football';
  // Probable stream matches per channel of `selectedFixture`, index-aligned
  // with `selectedFixture.channels`. Empty means "no playable match" (or still
  // loading).
  let fixtureMatches: ChannelMatch[][] = [];
  let fixtureMatchLoading = false;
  // Bumped on every open/close so a late response cannot paint a closed modal.
  let fixtureMatchToken = 0;
  // The Rust side caches the match index; it has to be rebuilt whenever the
  // stream list changes (startup, server switch).
  let matcherReady = false;
  
  // Favorites are stored by stream_id and persisted on the Rust side
  let favorites: Favorite[] = [];
  let favoriteIds = new Set<number>();
  
  // Only the recent-channels list is kept as a named channel list.
  const channelListNames: ChannelListView[] = ['recent'];
  let channelLists: Record<ChannelListView, Favorite[]> = {
    recent: []
  };
  const channelListLabels: Record<ChannelListView, string> = {
    recent: 'Recent'
  };
  const channelListNavLabels: Record<ChannelListView, string> = {
    recent: 'Recent'
  };
  function isChannelListView(view: typeof activeView): view is ChannelListView {
    return view in channelListLabels;
  }
  
  let liveCategories: Category[] = [];
  let vodCategories: Category[] = [];
  let seriesCategories: Category[] = [];
  
  let liveStreams: Stream[] = [];
  // Category whose channels are currently loaded, so the header can name it.
  let liveCategoryId = '';
  let vodStreams: VodStream[] = [];
  let seriesStreams: SeriesStream[] = [];
  let allLiveStreams: Stream[] = []; // All live channels for global search
  let allVodStreams: VodStream[] = []; // All movies for global movie search
  let allSeriesStreams: SeriesStream[] = []; // All series for global series search
  let searchLoading = false;
  let searchLoadError = '';
  let vodSearchLoading = false;
  let vodSearchLoadError = '';
  let seriesSearchLoading = false;
  let seriesSearchLoadError = '';
  let vodSearchActive = false;
  let seriesSearchActive = false;
  
  let selectedSeries: SeriesStream | null = null;
  let seriesEpisodes: Record<string, Episode[]> = {};
  
  let searchQuery = '';
  let loading = false;
  let error = '';
  
  // Player
  let showPlayer = false;
  let playerUrl = '';
  let playerTitle = '';
  let playerError = '';
  let videoEl: HTMLVideoElement | null = null;
  let playerContainerEl: HTMLDivElement | null = null;
  let mpvStageEl: HTMLDivElement | null = null;
  // The scrolling region below the header; sidebar navigation resets it.
  let contentBodyEl: HTMLDivElement | null = null;
  let hlsInstance: Hls | null = null;
  let transcodeFallbackTried = false;
  let playerStatus = '';
  let playerCodecInfo: StreamInfo | null = null;
  let playbackMode: PlaybackMode = 'native';
  let playbackReason = '';
  let playbackWarning = '';
  let isTranscodedLive = false;
  let transcodeRestartCount = 0;
  let playbackWatchdog: ReturnType<typeof setTimeout> | null = null;
  let playerCursorHidden = false;
  let cursorHideTimer: ReturnType<typeof setTimeout> | null = null;

  // Channel switching state (only for live TV channels)
  let currentChannelStream: Stream | null = null;
  let currentChannelList: Stream[] = [];
  let currentChannelIndex: number = -1;
  
  // VOD custom controls (native controls have no seek bar for the
  // on-the-fly fragmented MP4 produced by the transcode proxy).
  let isVod = false;
  let mediaDuration = 0;
  let seekOffset = 0;
  let displayTime = 0;
  let transcodeBaseUrl = '';
  let isPlaying = false;

  // Playback engine (this branch): 'mpv' renders natively (embedded in the
  // app on X11) and handles every codec; 'webkit' keeps the old hls.js/
  // ffmpeg-proxy path for comparison.
  type PlayerEngine = 'mpv' | 'webkit';
  let playerEngine: PlayerEngine = 'mpv';
  let mpvInfo: MpvAvailability | null = null;
  let mpvRuntime: MpvRuntimeState = emptyMpvState();
  let mpvError = '';
  let mpvStarting = false;
  let mpvUnlisten: UnlistenFn | null = null;
  
  // Load saved config and favorites on mount
  onMount(async () => {
    // Restore the saved theme before the rest of the UI settles.
    void themeStore.init();
    // Version comes from the Rust backend so the UI never drifts from the build.
    try {
      appVersion = await invoke<string>('app_version');
    } catch (e) {
      console.warn('[app] version lookup failed', e);
    }
    // Detect the native mpv engine early; fall back to WebKit when missing.
    try {
      mpvInfo = await mpvAvailable();
    } catch (e) {
      console.warn('[mpv] availability check failed', e);
      mpvInfo = { available: false, binary: '', version: '', source: '' };
    }
    const savedEngine = localStorage.getItem('playerEngine');
    if (!mpvInfo.available) {
      playerEngine = 'webkit';
    } else if (savedEngine === 'webkit' || savedEngine === 'mpv') {
      playerEngine = savedEngine;
    } else {
      playerEngine = 'mpv';
    }
    console.info('[player] engine:', playerEngine, '| mpv available:', mpvInfo.available, '| saved:', savedEngine);
    try {
      mpvUnlisten = await listenMpvEvents(handleMpvEvent);
    } catch (e) {
      console.warn('[mpv] could not subscribe to mpv events', e);
    }
    try {
      catalogUnlisten = await listen('catalog-refreshed', () => {
        void loadCatalogData();
      });
    } catch (e) {
      console.warn('[catalog] could not subscribe to refresh events', e);
    }
    window.addEventListener('resize', handlePlayerResize);
    window.addEventListener('keydown', handleGlobalKeydown);

    try {
      const savedFavorites = await invoke<Favorite[]>('load_favorites');
      favorites = savedFavorites ?? [];
      favoriteIds = new Set(favorites.map(f => f.stream_id));
    } catch (e) {
      console.error('Failed to load favorites:', e);
    }
    await Promise.all(channelListNames.map(async (name) => {
      try {
        const saved = await invoke<Favorite[]>('load_channel_list', { name });
        channelLists[name] = name === 'recent' ? (saved ?? []).slice(0, 20) : (saved ?? []);
      } catch (e) {
        console.error(`Failed to load ${name} list:`, e);
      }
    }));
    channelLists = { ...channelLists };
    try {
      const config = await invoke<ServerConfig | null>('load_server_config');
      if (config) {
        serverConfig = config;
        await loadAllCategories();
        // Load all live channels in background for global search
        loadAllLiveStreams();
        // Load persisted diffs first, then schedule the first automatic check
        // a minute later so it does not compete with the startup request burst.
        await loadCatalogData();
        scheduleCatalogRefresh();
      } else {
        openConfigModal();
      }
    } catch (e) {
      console.error('Failed to load config:', e);
      openConfigModal();
    }
    // Hourly wake-up; the backend decides whether a new daily fetch is due.
    // A failed background check also drives the per-minute retry loop.
    catalogTimer = setInterval(() => {
      if (serverConfig) scheduleCatalogRefresh(0);
    }, 60 * 60 * 1000);

    // Fetch both schedules straight away so the sidebar badges are accurate
    // before either view is ever opened. The views reuse these cached results;
    // their Refresh buttons force a re-fetch.
    void loadSchedule('football');
    void loadSchedule('nba');
    // The badges count live matches, so the clock must tick on every view.
    setFixtureTicker(true);
  });

  onDestroy(() => {
    window.removeEventListener('resize', handlePlayerResize);
    window.removeEventListener('keydown', handleGlobalKeydown);
    mpvUnlisten?.();
    catalogUnlisten?.();
    clearCatalogRetry();
    if (catalogTimer) clearInterval(catalogTimer);
    setFixtureTicker(false);
    void mpvStop().catch(() => {});
    void embedHide().catch(() => {});
  });
  
  async function loadAllCategories() {
    if (!serverConfig) return;
    loading = true;
    error = '';
    try {
      // Fetch sequentially: some IPTV CDN proxies answer parallel bursts with
      // HTTP 461 (rate limited).
      liveCategories = await invoke<Category[]>('get_categories', { config: serverConfig });
      vodCategories = await invoke<Category[]>('get_vod_categories', { config: serverConfig });
      seriesCategories = await invoke<Category[]>('get_series_categories', { config: serverConfig });
    } catch (e) {
      error = 'Failed to load categories: ' + String(e);
    } finally {
      loading = false;
    }
  }

  async function loadCatalogData() {
    catalogLoading = true;
    try {
      catalogData = await invoke<CatalogView>('load_catalog_data');
      if (!catalogData.reports.some(r => r.date === selectedReportDate)) {
        selectedReportDate = catalogData.reports[0]?.date ?? '';
      }
      catalogError = '';
    } catch (e) {
      catalogError = 'Failed to load data changes: ' + String(e);
    } finally {
      catalogLoading = false;
    }
  }

  async function refreshCatalogData(force: boolean): Promise<boolean> {
    if (!serverConfig) return false;
    // Another check (manual click, hourly tick or the retry loop) is already
    // running; the retry scheduler will try again shortly.
    if (catalogRefreshing) return false;
    catalogRefreshing = true;
    catalogError = '';
    try {
      await invoke('refresh_catalog', { config: serverConfig, force });
      selectedReportDate = '';
      clearCatalogRetry();
      await loadCatalogData();
      return true;
    } catch (e) {
      catalogError = 'Failed to refresh catalog: ' + String(e);
      return false;
    } finally {
      catalogRefreshing = false;
    }
  }

  function clearCatalogRetry() {
    if (catalogRetryTimer) {
      clearTimeout(catalogRetryTimer);
      catalogRetryTimer = null;
    }
    catalogRetryPending = false;
  }

  // Schedule the next automatic check. The first one waits a minute so the
  // startup burst of category/search requests is over; a failed check retries
  // every minute until the backend reports success.
  function scheduleCatalogRefresh(delayMs = CATALOG_RETRY_DELAY_MS) {
    if (!serverConfig) return;
    clearCatalogRetry();
    catalogRetryPending = true;
    catalogRetryTimer = setTimeout(() => {
      catalogRetryTimer = null;
      catalogRetryPending = false;
      void refreshCatalogWithRetry(false);
    }, delayMs);
  }

  async function refreshCatalogWithRetry(force: boolean) {
    const ok = await refreshCatalogData(force);
    if (!ok) scheduleCatalogRefresh();
  }

  // Load a sport's fixtures once, unless `force` is set (manual Refresh).
  async function loadSchedule(sport: FixtureSport, force: boolean = false) {
    const feed = feeds[sport];
    if (feed.loading) return;
    if (feed.loaded && !force) return;
    setFeed(sport, { loading: true, error: '' });
    try {
      const schedule = await invoke<FixtureSchedule>(FIXTURE_SPORTS[sport].command);
      setFeed(sport, { schedule, loaded: true, loading: false });
    } catch (e) {
      setFeed(sport, {
        loading: false,
        error: `${FIXTURE_SPORTS[sport].errorLabel}: ${String(e)}`,
      });
    }
  }

  function setFeed(sport: FixtureSport, patch: Partial<FixtureFeed>) {
    feeds = { ...feeds, [sport]: { ...feeds[sport], ...patch } };
  }

  // Local calendar day, used to keep only today/tomorrow from a page that
  // publishes weeks ahead.
  function localDayIndex(ms: number): number {
    const date = new Date(ms);
    return date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate();
  }

  // Fixtures the view should show: everything for sports whose page already
  // covers one day, otherwise the next `daysAhead` local days (today included).
  // If `matchUpcoming` is true, also filter out matches whose live window
  // has already ended (i.e., finished matches).
  function fixturesForSport(
    sport: FixtureSport,
    schedule: FixtureSchedule,
    nowMs: number
  ): Fixture[] {
    const daysAhead = FIXTURE_SPORTS[sport].daysAhead;
    const matchUpcoming = FIXTURE_SPORTS[sport].matchUpcoming;
    const liveWindowSeconds = FIXTURE_SPORTS[sport].liveWindowSeconds;
    const nowSeconds = nowMs / 1000;
    
    if (!daysAhead && !matchUpcoming) return schedule.fixtures;
    
    const allowed = new Set<number>();
    const cursor = new Date(nowMs);
    for (let offset = 0; offset <= daysAhead; offset += 1) {
      allowed.add(localDayIndex(cursor.getTime()));
      cursor.setDate(cursor.getDate() + 1);
    }
    
    return schedule.fixtures.filter((fixture) => {
      if (fixture.timestamp <= 0) return false;
      if (!allowed.has(localDayIndex(fixture.timestamp * 1000))) return false;
      // If matchUpcoming is true, hide matches whose live window has ended
      if (matchUpcoming && fixture.timestamp + liveWindowSeconds <= nowSeconds) return false;
      return true;
    });
  }

  // Time in the viewer's local timezone, prefixed with the weekday when the
  // fixture is not today (a today+tomorrow list would otherwise be ambiguous).
  // `nowMs` is passed in so the prefix rolls over at midnight with the clock.
  function formatKickOff(timestamp: number, nowMs: number): string {
    if (!timestamp) return '--:--';
    const date = new Date(timestamp * 1000);
    const time = date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    if (localDayIndex(date.getTime()) === localDayIndex(nowMs)) return time;
    return `${date.toLocaleDateString([], { weekday: 'short' })} ${time}`;
  }

  // Stable identity for a fixture; used to key the set of live matches.
  function fixtureKey(fixture: Fixture): string {
    return `${fixture.competition}|${fixture.home}|${fixture.away}|${fixture.timestamp}`;
  }

  // Keys of every fixture whose live window spans `nowMs`. Takes the clock and
  // the window as arguments so the reactive statement below tracks them
  // directly - Svelte cannot see inside a function that reads `now` on its own.
  function buildLiveFixtureKeys(
    fixtures: Fixture[],
    nowMs: number,
    windowSeconds: number
  ): Set<string> {
    const keys = new Set<string>();
    const nowSeconds = nowMs / 1000;
    for (const fixture of fixtures) {
      if (!fixture.timestamp) continue;
      const elapsed = nowSeconds - fixture.timestamp;
      if (elapsed >= 0 && elapsed < windowSeconds) {
        keys.add(fixtureKey(fixture));
      }
    }
    return keys;
  }

  // The view currently on screen maps onto one sport; `null` for every other
  // view. `activeView` stays the single source of truth for navigation.
  function fixtureSportFor(view: typeof activeView): FixtureSport | null {
    if (view === 'liveFootball') return 'football';
    if (view === 'liveNba') return 'nba';
    return null;
  }

  $: fixtureSport = fixtureSportFor(activeView);
  $: isFixtureView = fixtureSport !== null;
  $: activeSport = fixtureSport ?? 'football';
  $: feed = feeds[activeSport];

  // Live keys for both sports so the sidebar badges stay correct on any view.
  // `feeds` is referenced here on purpose: Svelte only tracks dependencies it
  // can see in this statement, not the ones inside the helpers.
  $: liveKeysBySport = {
    football: buildLiveFixtureKeys(
      fixturesForSport('football', feeds.football.schedule, now),
      now,
      FIXTURE_SPORTS.football.liveWindowSeconds
    ),
    nba: buildLiveFixtureKeys(
      fixturesForSport('nba', feeds.nba.schedule, now),
      now,
      FIXTURE_SPORTS.nba.liveWindowSeconds
    ),
  };

  // Re-evaluated whenever the schedule or the clock changes.
  $: visibleFixtures = fixturesForSport(activeSport, feed.schedule, now);
  $: liveFixtureKeys = liveKeysBySport[activeSport];

  // Short label for a channel's classification, shown as a badge in the
  // channel list.
  function channelKindLabel(kind: ScheduleChannel['kind']): string {
    switch (kind) {
      case 'free':
        return 'Free';
      case 'pay':
        return 'Pay TV';
      case 'iptv':
        return 'IPTV';
      default:
        return 'Other';
    }
  }

  // Open the channel list for a fixture, or close it. Diffuser names are
  // matched against our channel list so the modal can offer playable streams;
  // football does that only while the match is live, NBA for any listed game.
  function selectFixture(fixture: Fixture | null) {
    selectedFixture = fixture;
    selectedSport = activeSport;
    fixtureMatchToken += 1;
    fixtureMatches = [];
    fixtureMatchLoading = false;
    if (!fixture || fixture.channels.length === 0) return;
    const config = FIXTURE_SPORTS[selectedSport];
    const matchable =
      config.matchUpcoming || liveKeysBySport[selectedSport].has(fixtureKey(fixture));
    if (matchable) void loadFixtureMatches(fixture, fixtureMatchToken);
  }

  // Run the backend matcher over every diffuser name of the open fixture.
  // The channel list is loaded (once) and the index warmed if needed, so the
  // first modal open pays the cost and later ones are a single round trip.
  async function loadFixtureMatches(fixture: Fixture, token: number) {
    fixtureMatchLoading = true;
    try {
      if (!allLiveStreams.length) await loadAllLiveStreams();
      if (!allLiveStreams.length) throw new Error('channel list unavailable');
      if (!matcherReady) {
        await invoke('set_matcher_streams', { streams: allLiveStreams });
        matcherReady = true;
      }
      const names = fixture.channels.map((channel) => channel.name);
      const matches = await invoke<ChannelMatch[][]>('match_fixture_channels', { names });
      // Ignore stale answers: another fixture was opened meanwhile.
      if (token !== fixtureMatchToken || selectedFixture !== fixture) return;
      fixtureMatches = matches;
    } catch (e) {
      console.error('Failed to match fixture channels:', e);
      if (token === fixtureMatchToken) fixtureMatches = [];
    } finally {
      if (token === fixtureMatchToken) fixtureMatchLoading = false;
    }
  }

  // Streams behind the proposed matches of one diffuser, in proposal order
  // (FHD first), so channel up/down cycles through the fixture's feeds only.
  function fixtureMatchStreams(channelIndex: number): Stream[] {
    const matches = fixtureMatches[channelIndex];
    if (!matches?.length) return [];
    const byId = new Map(allLiveStreams.map((stream) => [stream.stream_id, stream]));
    return matches
      .map((match) => byId.get(match.stream_id))
      .filter((stream): stream is Stream => stream !== undefined);
  }

  // Play one proposed match from the fixture modal.
  function playFixtureMatch(channelIndex: number, match: ChannelMatch) {
    const stream = allLiveStreams.find((s) => s.stream_id === match.stream_id);
    if (!stream) return;
    void playLiveStream(stream, fixtureMatchStreams(channelIndex));
  }

  // Move focus into the dialog when it opens, so Escape and Tab start from
  // the modal rather than from whatever row was clicked behind it.
  function focusOnMount(node: HTMLElement) {
    node.focus();
    return {};
  }

  // The badges depend on wall-clock time, so the clock needs to tick on every
  // view, not just one. Started on mount, stopped on destroy.
  function setFixtureTicker(active: boolean) {
    if (active && !fixtureClock) {
      now = Date.now();
      fixtureClock = setInterval(() => {
        now = Date.now();
      }, 30 * 1000);
    } else if (!active && fixtureClock) {
      clearInterval(fixtureClock);
      fixtureClock = null;
    }
  }

  // Live fixtures are lifted out of their competition group and pinned to the
  // top of the view, so they need their league spelled out on the row itself.
  $: liveFixtures = visibleFixtures
    .filter((fixture) => liveFixtureKeys.has(fixtureKey(fixture)))
    .slice()
    .sort((a, b) => a.timestamp - b.timestamp);

  // Everything not currently live, grouped by competition and ordered by each
  // group's earliest kick-off.
  $: fixtureGroups = (() => {
    const byCompetition = new Map<string, Fixture[]>();
    for (const fixture of visibleFixtures) {
      if (liveFixtureKeys.has(fixtureKey(fixture))) continue;
      const list = byCompetition.get(fixture.competition);
      if (list) {
        list.push(fixture);
      } else {
        byCompetition.set(fixture.competition, [fixture]);
      }
    }
    const groups: FixtureGroup[] = Array.from(byCompetition.entries()).map(
      ([competition, fixtures]) => ({
        competition,
        fixtures: fixtures
          .slice()
          .sort((a, b) => a.timestamp - b.timestamp),
      })
    );
    groups.sort(
      (a, b) => (a.fixtures[0]?.timestamp ?? 0) - (b.fixtures[0]?.timestamp ?? 0)
    );
    return groups;
  })();

  // Live block first (only while something is live), then the competition
  // groups. Kept as one list so both kinds of block share a single template.
  $: fixtureSections = [
    ...(liveFixtures.length
      ? [{ live: true, competition: 'Live now', fixtures: liveFixtures }]
      : []),
    ...fixtureGroups.map(
      (group): FixtureSection => ({ live: false, ...group })
    ),
  ];

  function openConfigModal() {
    configForm = serverConfig
      ? { url: serverConfig.url, username: serverConfig.username, password: serverConfig.password }
      : { url: '', username: '', password: '' };
    configError = '';
    showConfigModal = true;
  }

  function openThemeSelector() {
    showThemeSelector = true;
  }

  // Keyboard activation for clickable cards (Enter/Space).
  function handleCardKeydown(e: KeyboardEvent, action: () => void) {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      action();
    }
  }
  
  function normalizeUrl(raw: string): string {
    let url = raw.trim();
    if (!url) return url;
    if (!/^https?:\/\//i.test(url)) url = 'http://' + url;
    return url.replace(/\/+$/, '');
  }

  // Building the live URL locally avoids an IPC round-trip on every card click.
  function buildLiveUrl(streamId: number): string {
    if (!serverConfig) return '';
    return `${normalizeUrl(serverConfig.url)}/live/${serverConfig.username.trim()}/${serverConfig.password}/${streamId}.m3u8`;
  }
  
  async function saveConfig() {
    try {
      // Check if running inside Tauri
      if (!(window as any).__TAURI_INTERNALS__) {
        throw new Error('App must be run in the Tauri desktop window, not a browser');
      }
      configError = '';
      const url = normalizeUrl(configForm.url);
      if (!url) throw new Error('Server URL is required');
      if (!configForm.username.trim()) throw new Error('Username is required');
      if (!configForm.password) throw new Error('Password is required');
      
      const config: ServerConfig = {
        url,
        username: configForm.username.trim(),
        password: configForm.password
      };
      await invoke('save_server_config', { config });
      serverConfig = config;
      showConfigModal = false;
      await loadAllCategories();
      loadAllLiveStreams();
      // New server: establish a fresh baseline instead of reusing old diffs.
      await loadCatalogData();
      void refreshCatalogWithRetry(true);
    } catch (e) {
      configError = 'Failed to save config: ' + String(e);
    }
  }
  
  async function loadLiveStreams(categoryId: string) {
    if (!serverConfig) return;
    loading = true;
    error = '';
    try {
      liveStreams = await invoke<Stream[]>('get_streams', { config: serverConfig, categoryId });
      liveCategoryId = categoryId;
      activeView = 'live';
    } catch (e) {
      error = 'Failed to load streams: ' + String(e);
    } finally {
      loading = false;
    }
  }
  
  async function loadVodStreams(categoryId: string) {
    if (!serverConfig) return;
    loading = true;
    error = '';
    try {
      vodStreams = await invoke<VodStream[]>('get_vod_streams', { config: serverConfig, categoryId });
      vodSearchActive = false;
      activeView = 'vod';
    } catch (e) {
      error = 'Failed to load VOD streams: ' + String(e);
    } finally {
      loading = false;
    }
  }
  
  async function loadSeriesStreams(categoryId: string) {
    if (!serverConfig) return;
    loading = true;
    error = '';
    try {
      seriesStreams = await invoke<SeriesStream[]>('get_series_streams', { config: serverConfig, categoryId });
      seriesSearchActive = false;
      selectedSeries = null;
      activeView = 'series';
    } catch (e) {
      error = 'Failed to load series: ' + String(e);
    } finally {
      loading = false;
    }
  }
  
  async function loadSeriesInfo(series: SeriesStream) {
    if (!serverConfig) return;
    loading = true;
    error = '';
    try {
      const info = await invoke<SeriesInfo>('get_series_info', { config: serverConfig, seriesId: series.series_id });
      selectedSeries = info.info;
      seriesEpisodes = info.episodes;
      searchQuery = '';
      lastSearchActive = false;
      vodSearchActive = false;
      seriesSearchActive = false;
      activeView = 'series';
    } catch (e) {
      error = 'Failed to load series info: ' + String(e);
    } finally {
      loading = false;
    }
  }
  
  async function toggleFavorite(stream: Stream) {
    if (favoriteIds.has(stream.stream_id)) {
      favorites = favorites.filter(f => f.stream_id !== stream.stream_id);
      favoriteIds.delete(stream.stream_id);
      // Reassign to trigger Svelte reactivity
      favoriteIds = new Set(favoriteIds);
    } else {
      const fav: Favorite = {
        stream_id: stream.stream_id,
        name: stream.name,
        stream_icon: stream.stream_icon
      };
      favorites = [...favorites, fav];
      favoriteIds = new Set(favoriteIds).add(stream.stream_id);
    }
    try {
      await invoke('save_favorites', { favorites });
    } catch (e) {
      error = 'Failed to save favorites: ' + String(e);
    }
  }
  
  // Reactive filtered favorites for the favorites view.
  // searchQuery is referenced directly so Svelte re-runs this when typing.
  let filteredFavorites: Favorite[] = [];
  $: {
    const query = searchQuery.trim().toLowerCase();
    filteredFavorites = query
      ? favorites.filter(f => f.name.toLowerCase().includes(query))
      : favorites;
  }
  
  // Named channel lists are searched locally as well - no API call needed.
  $: activeChannelList = isChannelListView(activeView) ? channelLists[activeView] : [];
  $: filteredChannelList = searchQuery.trim()
    ? activeChannelList.filter(f => f.name.toLowerCase().includes(searchQuery.trim().toLowerCase()))
    : activeChannelList;
  $: channelListLabel = isChannelListView(activeView) ? channelListLabels[activeView] : '';

  // Name of the live category whose channels are open, shown beside the title.
  $: liveCategoryName =
    liveCategories.find(c => c.category_id === liveCategoryId)?.category_name ?? '';

  const EMPTY_KIND_DIFF: KindDiff = { added: [], dropped: [] };
  $: activeReport = catalogData.reports.find(r => r.date === selectedReportDate)
    ?? catalogData.reports[0]
    ?? null;
  $: activeKindDiff = activeReport
    ? activeReport[dataDiffTab]
    : EMPTY_KIND_DIFF;
  $: totalChanges = catalogData.total_changes;

  // Movies and series search across every category. These are explicit
  // reactive statements because Svelte cannot track searchQuery read inside
  // a function called from the template.
  let filteredVodStreams: VodStream[] = [];
  let filteredSeriesStreams: SeriesStream[] = [];
  let filteredSeriesEpisodes: Record<string, Episode[]> = {};
  $: {
    const query = searchQuery.trim().toLowerCase();
    const vodSource = vodSearchActive ? allVodStreams : vodStreams;
    filteredVodStreams = query
      ? vodSource.filter(s => s.name.toLowerCase().includes(query))
      : vodSource;
    const seriesSource = seriesSearchActive ? allSeriesStreams : seriesStreams;
    filteredSeriesStreams = query
      ? seriesSource.filter(s => s.name.toLowerCase().includes(query))
      : seriesSource;
    if (!query) {
      filteredSeriesEpisodes = seriesEpisodes;
    } else {
      const episodesBySeason: Record<string, Episode[]> = {};
      for (const [season, episodes] of Object.entries(seriesEpisodes)) {
        const seasonMatches = season.toLowerCase().includes(query);
        const matches = seasonMatches
          ? episodes
          : episodes.filter(e =>
              e.title.toLowerCase().includes(query) ||
              String(e.episode_num) === query
            );
        if (matches.length) episodesBySeason[season] = matches;
      }
      filteredSeriesEpisodes = episodesBySeason;
    }
  }

  type SearchScope = 'live' | 'vod' | 'series' | 'favorites' | 'channels';
  function getSearchScope(
    view: typeof activeView,
    category: typeof activeCategory
  ): SearchScope {
    if (view === 'favorites') return 'favorites';
    if (isChannelListView(view)) return 'channels';
    if (view === 'vod' || (view === 'categories' && category === 'vod')) return 'vod';
    if (view === 'series' || (view === 'categories' && category === 'series')) return 'series';
    return 'live';
  }

  $: searchScope = getSearchScope(activeView, activeCategory);
  $: searchPlaceholder = searchScope === 'vod'
    ? 'Search all movies...'
    : searchScope === 'series'
      ? 'Search all series...'
      : searchScope === 'favorites'
        ? 'Search favorites...'
        : searchScope === 'channels'
          ? `Search ${channelListLabel || 'list'} channels...`
          : 'Search live channels...';
  
  // Global live-channel search results.
  $: filteredAllStreams = searchQuery.trim()
    ? (allLiveStreams || []).filter(s => s.name.toLowerCase().includes(searchQuery.trim().toLowerCase()))
    : [];
  
  let lastSearchActive = false;
  let viewBeforeSearch: typeof activeView = 'categories';
  $: {
    const isSearching = searchQuery.trim().length > 0;
    const scope = getSearchScope(activeView, activeCategory);
    if (isSearching && !lastSearchActive) {
      // Remember where we came from so clearing search returns there.
      if (activeView !== 'search') viewBeforeSearch = activeView;
      if (scope === 'vod') {
        vodSearchActive = true;
        activeView = 'vod';
        if (!allVodStreams.length && !vodSearchLoading) loadAllVodStreams();
      } else if (scope === 'series') {
        seriesSearchActive = true;
        activeView = 'series';
        if (!allSeriesStreams.length && !seriesSearchLoading) loadAllSeriesStreams();
      } else if (scope !== 'favorites' && scope !== 'channels') {
        activeView = 'search';
      }
    } else if (!isSearching && lastSearchActive) {
      activeView = viewBeforeSearch;
      vodSearchActive = false;
      seriesSearchActive = false;
    }
    lastSearchActive = isSearching;
  }
  
  // In-flight load, shared so concurrent callers (search focus + fixture
  // modal) await the same request instead of racing each other.
  let allLiveStreamsLoad: Promise<void> | null = null;

  function loadAllLiveStreams(): Promise<void> {
    if (!serverConfig) return Promise.resolve();
    if (allLiveStreamsLoad) return allLiveStreamsLoad;
    searchLoading = true;
    searchLoadError = '';
    allLiveStreamsLoad = (async () => {
      try {
        allLiveStreams = await invoke<Stream[]>('get_all_live_streams', { config: serverConfig });
        // New list: the Rust match index must be rebuilt before the next query.
        matcherReady = false;
      } catch (e) {
        searchLoadError = 'Failed to load channels: ' + String(e);
        console.error('Failed to load all live streams for search:', e);
      } finally {
        searchLoading = false;
        allLiveStreamsLoad = null;
      }
    })();
    return allLiveStreamsLoad;
  }

  async function loadAllVodStreams() {
    if (!serverConfig || vodSearchLoading) return;
    vodSearchLoading = true;
    vodSearchLoadError = '';
    try {
      allVodStreams = await invoke<VodStream[]>('get_all_vod_streams', { config: serverConfig });
    } catch (e) {
      vodSearchLoadError = 'Failed to load movies: ' + String(e);
      console.error('Failed to load all movies for search:', e);
    } finally {
      vodSearchLoading = false;
    }
  }

  async function loadAllSeriesStreams() {
    if (!serverConfig || seriesSearchLoading) return;
    seriesSearchLoading = true;
    seriesSearchLoadError = '';
    try {
      allSeriesStreams = await invoke<SeriesStream[]>('get_all_series_streams', { config: serverConfig });
    } catch (e) {
      seriesSearchLoadError = 'Failed to load series: ' + String(e);
      console.error('Failed to load all series for search:', e);
    } finally {
      seriesSearchLoading = false;
    }
  }

  // Preload the right dataset as soon as the search field gets focus.
  function ensureSearchDataLoaded() {
    if (searchScope === 'vod') {
      if (!allVodStreams.length && !vodSearchLoading) loadAllVodStreams();
    } else if (searchScope === 'series') {
      if (!allSeriesStreams.length && !seriesSearchLoading) loadAllSeriesStreams();
    } else if (searchScope === 'live') {
      if (!allLiveStreams.length && !searchLoading) loadAllLiveStreams();
    }
  }
  
  function clearSearch() {
    searchQuery = '';
    activeView = viewBeforeSearch;
    vodSearchActive = false;
    seriesSearchActive = false;
  }

  // Switching sections resets any active search so its results never leak
  // into a different view.
  function switchView(view: typeof activeView, category: typeof activeCategory = activeCategory) {
    searchQuery = '';
    lastSearchActive = false;
    vodSearchActive = false;
    seriesSearchActive = false;
    activeView = view;
    activeCategory = category;
    // Every sidebar entry opens at the top; otherwise a scrolled list leaks its
    // position into the next view.
    contentBodyEl?.scrollTo({ top: 0, left: 0 });
    const sport = fixtureSportFor(view);
    if (sport) void loadSchedule(sport);
  }
  
  async function toggleFavoriteById(streamId: number) {
    favorites = favorites.filter(f => f.stream_id !== streamId);
    favoriteIds.delete(streamId);
    favoriteIds = new Set(favoriteIds);
    try {
      await invoke('save_favorites', { favorites });
    } catch (e) {
      error = 'Failed to save favorites: ' + String(e);
    }
  }
  
  // Keep the 20 most recently opened live channels, newest first, in a
  // dedicated Tauri store so they survive app restarts.
  async function rememberRecentChannel(channel: Favorite | Stream) {
    const entry: Favorite = {
      stream_id: channel.stream_id,
      name: channel.name,
      stream_icon: channel.stream_icon ?? '',
    };
    channelLists.recent = [entry, ...channelLists.recent.filter(c => c.stream_id !== entry.stream_id)].slice(0, 20);
    try {
      await invoke('save_channel_list', { name: 'recent', channels: channelLists.recent });
    } catch (e) {
      console.error('Failed to save recent channels:', e);
    }
  }
  
  async function playFavorite(fav: Favorite) {
    const url = buildLiveUrl(fav.stream_id);
    if (!url) return;
    
    // Track the current channel and its list for channel switching
    // For favorites, we use the liveStreams list as the reference
    const stream = liveStreams.find(s => s.stream_id === fav.stream_id);
    if (stream) {
      currentChannelStream = stream;
      currentChannelList = liveStreams;
      currentChannelIndex = currentChannelList.findIndex(s => s.stream_id === fav.stream_id);
    } else {
      currentChannelStream = null;
      currentChannelList = [];
      currentChannelIndex = -1;
    }
    
    openPlayer(url, fav.name);
    await rememberRecentChannel(fav);
  }
  
  async function playLiveStream(stream: Stream, streamList: Stream[] = [], preserveFullscreen: boolean = false) {
    const url = buildLiveUrl(stream.stream_id);
    if (!url) return;
    
    // Track the current channel and its list for channel switching
    currentChannelStream = stream;
    currentChannelList = streamList.length > 0 ? streamList : liveStreams;
    currentChannelIndex = currentChannelList.findIndex(s => s.stream_id === stream.stream_id);
    
    openPlayer(url, stream.name, preserveFullscreen);
    await rememberRecentChannel(stream);
  }
  
  async function playVodStream(stream: VodStream) {
    if (!serverConfig) return;
    try {
      const url = await invoke<string>('get_vod_url', { 
        config: serverConfig, 
        streamId: stream.stream_id, 
        extension: stream.container_extension 
      });
      // Reset channel tracking for non-live content
      currentChannelStream = null;
      currentChannelList = [];
      currentChannelIndex = -1;
      openPlayer(url, stream.name);
    } catch (e) {
      error = 'Failed to get VOD URL: ' + String(e);
    }
  }

  // Channel switching functions (only for live TV channels)
  function canSwitchChannel(): boolean {
    return currentChannelStream !== null && currentChannelList.length > 0 && currentChannelIndex >= 0;
  }

  function getResolution(height: number) {
    if (height >= 2160) return '4k';
    if (height >= 1440) return 'sqhd';
    if (height >= 1080) return 'fhd';
    if (height >= 720) return 'hd';
    return 'sd';
  }

  function getResolutionLabel(res: 'sd' | 'hd' | 'fhd' | 'sqhd' | '4k'): string {
    if (res === '4k') return '4K';
    if (res === 'sqhd') return '1.5K';
    return res.toUpperCase();
  }

  function switchToChannelAtIndex(index: number) {
    if (index >= 0 && index < currentChannelList.length) {
      const stream = currentChannelList[index];
      playLiveStream(stream, currentChannelList, mpvRuntime.fullscreen);
    }
  }

  function playNextChannel() {
    if (!canSwitchChannel()) return;
    const nextIndex = (currentChannelIndex + 1) % currentChannelList.length;
    switchToChannelAtIndex(nextIndex);
  }

  function playPrevChannel() {
    if (!canSwitchChannel()) return;
    const prevIndex = (currentChannelIndex - 1 + currentChannelList.length) % currentChannelList.length;
    switchToChannelAtIndex(prevIndex);
  }
  
  async function playEpisode(episode: Episode, seriesName: string) {
    if (!serverConfig) return;
    try {
      const url = await invoke<string>('get_series_url', { 
        config: serverConfig, 
        streamId: episode.stream_id, 
        extension: episode.container_extension 
      });
      openPlayer(url, `${seriesName} - S${episode.season}E${episode.episode_num} - ${episode.title}`);
    } catch (e) {
      error = 'Failed to get episode URL: ' + String(e);
    }
  }
  
  function clearCursorHideTimer() {
    if (cursorHideTimer) {
      clearTimeout(cursorHideTimer);
      cursorHideTimer = null;
    }
  }

  function revealPlayerCursor() {
    clearCursorHideTimer();
    playerCursorHidden = false;
    if (showPlayer && isPlaying) {
      cursorHideTimer = setTimeout(() => {
        if (showPlayer && isPlaying) playerCursorHidden = true;
      }, 2000);
    }
  }

  function forceShowPlayerCursor() {
    clearCursorHideTimer();
    playerCursorHidden = false;
  }

  function hidePlayerCursorWhilePlaying() {
    clearCursorHideTimer();
    playerCursorHidden = showPlayer && isPlaying;
  }

  function clearPlaybackWatchdog() {
    if (playbackWatchdog) {
      clearTimeout(playbackWatchdog);
      playbackWatchdog = null;
    }
  }

  async function openPlayer(url: string, title: string, preserveFullscreen: boolean = false) {
    playerUrl = url;
    playerTitle = title;
    playerError = '';
    forceShowPlayerCursor();
    showPlayer = true;
    await tick();
    await startWithCurrentEngine(url, title, preserveFullscreen);
  }

  async function startWithCurrentEngine(url: string, title: string, preserveFullscreen: boolean = false) {
    if (playerEngine === 'mpv' && mpvInfo?.available) {
      await startMpvPlayback(url, title, preserveFullscreen);
    } else {
      await startPlayback(url);
    }
  }

  async function switchEngine(engine: PlayerEngine) {
    if (engine === 'mpv' && !mpvInfo?.available) return;
    if (playerEngine === engine) return;
    playerEngine = engine;
    localStorage.setItem('playerEngine', engine);
    if (showPlayer && playerUrl) {
      await tick(); // ensure the MPV stage element exists before measuring
      await startWithCurrentEngine(playerUrl, playerTitle);
    }
  }

  function handleMpvEvent(event: MpvEvent) {
    mpvRuntime = reduceMpvEvent(mpvRuntime, event);
    updateMpvBitrate();
    if (event.event === 'file-loaded') {
      mpvStarting = false;
      mpvError = '';
      playerStatus = '';
      isPlaying = true;
    } else if (event.event === 'mpv-exited') {
      mpvStarting = false;
      isPlaying = false;
    } else if (event.event === 'end-file') {
      isPlaying = false;
    } else if (event.event === 'property-change') {
      if (event.name === 'pause') {
        isPlaying = !mpvRuntime.paused && !mpvRuntime.eof;
      } else if (event.name === 'fullscreen' && playerEngine === 'mpv' && mpvRuntime.active) {
        // mpv's OSC may toggle fullscreen itself; keep the X11 window in sync.
        void embedFullscreen(mpvRuntime.fullscreen).catch(() => {});
      }
    }
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    // The channel list is a modal, so Escape dismisses it first.
    if (e.key === 'Escape' && selectedFixture) {
      selectedFixture = null;
      return;
    }

    if (e.key === 'Escape' && showPlayer && mpvRuntime.fullscreen) {
      void mpvToggleFullscreen();
    }
    
    // Channel switching with arrow keys (only when player is open and playing a live channel)
    if (showPlayer && canSwitchChannel() && (playerEngine === 'mpv' || playerEngine === 'webkit')) {
      if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
        e.preventDefault();
        e.stopPropagation();
        playNextChannel();
      } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        playPrevChannel();
      }
    }
  }

  function handlePlayerResize() {
    if (!showPlayer || playerEngine !== 'mpv' || !mpvRuntime.active) return;
    // Wait for the browser to finish re-laying out before measuring.
    requestAnimationFrame(() => {
      const rect = getEmbedRect();
      if (rect) void embedReposition(rect).catch(() => {});
    });
  }

  /// Compute the player container's bounding rect in physical pixels so the
  /// embedded X11 window lines up with the Svelte player panel.
  function getEmbedRect(): EmbedRect | null {
    // Embed over the video stage only, leaving the controls panel visible.
    const el = mpvStageEl ?? playerContainerEl;
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    return {
      x: Math.round(r.left * dpr),
      y: Math.round(r.top * dpr),
      width: Math.max(1, Math.round(r.width * dpr)),
      height: Math.max(1, Math.round(r.height * dpr)),
    };
  }

  async function startMpvPlayback(url: string, title: string, preserveFullscreen: boolean = false) {
    await stopPlayback();
    mpvError = '';
    mpvStarting = true;
    // Initialize runtime with preserved fullscreen state
    const initialState = emptyMpvState();
    if (preserveFullscreen) {
      initialState.fullscreen = true;
    }
    mpvRuntime = { ...initialState, active: true, starting: true };
    playerError = '';
    playerStatus = 'Starting native MPV playback…';
    playbackWarning = '';
    playbackMode = 'native';
    playbackReason = 'mpv decodes this stream natively: no proxy, no transcode';
    playerCodecInfo = null;
    isVod = !/\/live\//i.test(url);
    mediaDuration = 0;
    seekOffset = 0;
    displayTime = 0;
    transcodeBaseUrl = '';
    isPlaying = false;
    // Create the X11 child window over the player panel before mpv starts,
    // so mpv can render into it via --wid. If embedding is unavailable
    // (non-X11), fall back to mpv's own window.
    try {
      const rect = getEmbedRect();
      if (rect) {
        const wid = await embedPrepare(rect);
        console.info('[mpv] embedded window:', wid || '(none — separate window)');
      }
    } catch (e) {
      console.warn('[mpv] embedding unavailable, using separate window', e);
      await embedHide().catch(() => {});
    }
    try {
      const info = await mpvStart(url, title, { fullscreen: preserveFullscreen });
      console.info('[mpv] started', info);
      // If preserving fullscreen, also set the Tauri window to fullscreen
      // and reposition the embedded window to fill the screen
      if (preserveFullscreen) {
        await embedFullscreen(true).catch(() => {});
        mpvRuntime = { ...mpvRuntime, fullscreen: true };
        // Wait for CSS transition and reposition the embedded window
        await tick();
        requestAnimationFrame(() => {
          const rect = getEmbedRect();
          if (rect) void embedReposition(rect).catch(() => {});
        });
      }
      startBitratePolling();
    } catch (e) {
      mpvStarting = false;
      mpvRuntime = emptyMpvState();
      playerStatus = '';
      mpvError = String(e);
      await embedHide().catch(() => {});
    }
  }

  async function stopPlayback() {
    clearPlaybackWatchdog();
    stopBitratePolling();
    playerStatus = '';
    isTranscodedLive = false;
    if (hlsInstance) {
      hlsInstance.destroy();
      hlsInstance = null;
    }
    const video = videoEl;
    if (video) {
      video.pause();
      video.removeAttribute('src');
      video.load();
    }
    try {
      await mpvStop();
    } catch {
      // mpv was not running: nothing to do.
    }
    try {
      await embedHide();
    } catch {
      // embedded window was already gone
    }
    mpvRuntime = emptyMpvState();
    mpvBitrateEma = 0;
    lastCacheBytes = 0;
    lastCacheTime = 0;
    mpvStarting = false;
  }

  function handlePlaybackReady() {
    clearPlaybackWatchdog();
    playerStatus = '';
  }

  function handlePlaybackWaiting() {
    if (isTranscodedLive && !playerError && !playerStatus) {
      playerStatus = 'Buffering optimized stream…';
    }
  }

  function watchTranscodedPlayback(originalUrl: string, video: HTMLVideoElement, decision: PlaybackDecision) {
    clearPlaybackWatchdog();
    playbackWatchdog = setTimeout(async () => {
      if (!showPlayer || !isTranscodedLive) return;
      if (video.readyState >= 3 && !video.paused) {
        playerStatus = '';
        return;
      }
      if (transcodeRestartCount < 1) {
        transcodeRestartCount += 1;
        playerStatus = 'Restarting optimized stream…';
        try {
          const transcodeUrl = await invoke<string>('get_transcode_url', {
            url: originalUrl,
            transcodeVideo: decision.mode === 'transcode',
            maxHeight: decision.maxHeight,
            hdrTonemap: decision.hdrTonemap,
            reason: decision.reason,
          });
          video.src = transcodeUrl;
          video.play().catch(() => {});
          watchTranscodedPlayback(originalUrl, video, decision);
        } catch (e) {
          clearPlaybackWatchdog();
          playerStatus = '';
          playerError = 'Failed to start optimized playback: ' + String(e);
        }
        return;
      }
      clearPlaybackWatchdog();
      playerStatus = '';
      playerError = 'This channel is slow to start. Try another variant or channel.';
    }, 12000);
  }
  
  // --- Codec policy -------------------------------------------------------
  // WebKitGTK's MSE/GStreamer stack decodes H.264 reliably. HEVC is mapped but
  // is unreliable on 1080p50 (flicker) and MPEG-2/MPEG-4 Part 2/VC-1 are not
  // exposed to MSE at all. AAC/MP3/Opus/Vorbis/FLAC audio is safe; AC-3,
  // E-AC-3, DTS, MP2 and AC-4 must be converted to AAC.
  const SAFE_VIDEO_CODECS = new Set(['h264', 'avc1']);
  const SAFE_AUDIO_CODECS = new Set(['aac', 'mp3', 'opus', 'vorbis', 'flac']);
  const HDR_TRANSFERS = new Set(['smpte2084', 'arib-std-b67']);

  function describeResolution(info: StreamInfo): string {
    return info.width > 0 && info.height > 0 ? `${info.width}x${info.height}` : 'unknown resolution';
  }

  function decidePlayback(info: StreamInfo | null): PlaybackDecision {
    const base = { maxHeight: 720, hdrTonemap: false, warning: '' };
    if (!info || !info.has_video) {
      return { ...base, mode: 'native', reason: 'no video stream (audio-only or unknown)' };
    }
    const video = (info.video_codec || '').toLowerCase();
    const audio = (info.audio_codec || '').toLowerCase();
    const res = describeResolution(info);
    const hdr = HDR_TRANSFERS.has((info.color_transfer || '').toLowerCase());
    const audioSafe = !info.has_audio || SAFE_AUDIO_CODECS.has(audio);

    if (SAFE_VIDEO_CODECS.has(video)) {
      if (audioSafe) {
        return { ...base, mode: 'native', reason: `H.264/${audio || 'no audio'} supported natively` };
      }
      return {
        ...base,
        mode: 'remux',
        reason: `H.264 video is fine but ${audio} audio needs AAC conversion`,
      };
    }

    if (video === 'hevc' || video === 'h265' || video === 'hvc1' || video === 'hev1') {
      return {
        ...base,
        mode: 'transcode',
        reason: `HEVC ${res} is not reliable in WebKitGTK; converting to H.264`,
        hdrTonemap: hdr,
        warning: info.height > 1080
          ? '4K channel: transcoding is heavy, playback may buffer. Try the HD variant if needed.'
          : '',
      };
    }

    return {
      ...base,
      mode: 'transcode',
      reason: `${video || 'unknown'} ${res} is not supported by WebKitGTK; converting to H.264`,
      hdrTonemap: hdr,
    };
  }

  async function probeStreamInfo(url: string): Promise<StreamInfo | null> {
    try {
      return await invoke<StreamInfo>('probe_stream_info', { url });
    } catch (e) {
      console.warn('[codec] probe failed, will try native playback first', e);
      return null;
    }
  }

  function logDecision(info: StreamInfo | null, decision: PlaybackDecision) {
    const summary = info
      ? `${info.video_codec || 'no-video'}/${info.audio_codec || 'no-audio'} ${describeResolution(info)} ${info.fps || ''}`.trim()
      : 'probe unavailable';
    console.info(`[codec] ${playerTitle}: ${summary} -> ${decision.mode} (${decision.reason})`);
    if (decision.warning) console.warn(`[codec] ${playerTitle}: ${decision.warning}`);
  }

  async function startTranscodedPlayback(url: string, decision: PlaybackDecision) {
    playerError = '';
    playerStatus = decision.mode === 'transcode' ? 'Converting stream to H.264…' : 'Optimising audio…';
    playbackWarning = decision.warning;
    isTranscodedLive = true;
    const transcodeUrl = await invoke<string>('get_transcode_url', {
      url,
      transcodeVideo: decision.mode === 'transcode',
      maxHeight: decision.maxHeight,
      hdrTonemap: decision.hdrTonemap,
      reason: decision.reason,
    });
    const video = videoEl;
    if (!video) return;
    video.src = transcodeUrl;
    video.play().catch(() => {});
    watchTranscodedPlayback(url, video, decision);
  }

  async function fallbackToTranscoding(url: string) {
    // Native playback failed: use the local ffmpeg proxy. Remux H.264 video
    // (cheap) but transcode anything else to H.264 so video stays visible.
    if (transcodeFallbackTried) return;
    transcodeFallbackTried = true;
    if (hlsInstance) {
      hlsInstance.destroy();
      hlsInstance = null;
    }
    if (!videoEl) return;
    try {
      const info = playerCodecInfo ?? await probeStreamInfo(url);
      playerCodecInfo = info;
      const decision = decidePlayback(info);
      if (decision.mode === 'native') {
        // The codec looked safe but the browser still refused it; force remux.
        decision.mode = 'remux';
        decision.reason = 'native playback failed; retrying through the local proxy';
      }
      playbackMode = decision.mode;
      playbackReason = decision.reason;
      logDecision(info, decision);
      await startTranscodedPlayback(url, decision);
    } catch (e) {
      playerError = 'Failed to start transcoding: ' + String(e);
    }
  }
  
  async function startPlayback(url: string) {
    await stopPlayback();
    transcodeFallbackTried = false;
    transcodeRestartCount = 0;
    isTranscodedLive = false;
    playerCodecInfo = null;
    playbackMode = 'native';
    playbackReason = '';
    playbackWarning = '';
    isVod = false;
    mediaDuration = 0;
    seekOffset = 0;
    displayTime = 0;
    transcodeBaseUrl = '';
    isPlaying = false;
    const video = videoEl;
    if (!video) return;
    
    const isHls = /\.m3u8(\?|$)/i.test(url);
    const isMkv = /\.mkv(\?|$)/i.test(url);
    
    // For MKV streams, use local transcoding server to convert to fragmented MP4
    if (isMkv) {
      try {
        playerError = '';
        isVod = true;
        // Duration lets us render a real seek bar; ffprobe only reads metadata.
        const [duration, transcodeUrl] = await Promise.all([
          invoke<number>('probe_media_duration', { url }).catch(() => 0),
          invoke<string>('get_transcode_url', { url, transcodeVideo: false }),
        ]);
        mediaDuration = duration;
        transcodeBaseUrl = transcodeUrl;
        video.src = transcodeUrl;
        video.play().catch(() => {});
      } catch (e) {
        playerError = 'Failed to start transcoding: ' + String(e);
      }
      return;
    }

    // Probe the stream once, then pick the cheapest playback strategy:
    //   native   -> H.264 + browser-safe audio, let hls.js/MSE play it
    //   remux    -> H.264 video, convert AC-3/E-AC-3/DTS/MP2 audio to AAC
    //   transcode-> MPEG-2/HEVC/MPEG-4/VC-1 video, convert to H.264/AAC
    // Probing is best-effort: if it fails we still try native playback and
    // rely on the error/`fragParsingError` fallback below.
    if (isHls) {
      const info = await probeStreamInfo(url);
      playerCodecInfo = info;
      const decision = decidePlayback(info);
      playbackMode = decision.mode;
      playbackReason = decision.reason;
      playbackWarning = decision.warning;
      logDecision(info, decision);

      if (decision.mode !== 'native') {
        try {
          await startTranscodedPlayback(url, decision);
          return;
        } catch (e) {
          // If the proxy cannot start, fall through to regular HLS playback.
          playerStatus = '';
          isTranscodedLive = false;
          console.warn('[codec] transcode proxy failed, falling back to native HLS', e);
        }
      }
    }
    
    if (isHls && Hls.isSupported()) {
      const hls = new Hls({ enableWorker: true, lowLatencyMode: true });
      hlsInstance = hls;
      hls.loadSource(url);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        video.play().catch(() => {});
      });
      hls.on(Hls.Events.ERROR, (_event, data) => {
        // fragParsingError means the browser can't decode the segment codec
        // (usually E-AC-3 audio). Switch to ffmpeg transcoding proxy instead.
        if (data.details === 'fragParsingError') {
          fallbackToTranscoding(url);
          return;
        }
        if (!data.fatal) return;
        if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
          hls.recoverMediaError();
          return;
        }
        // Network/manifest errors: give a friendly message with the HTTP code
        // when available so users know the stream is unavailable from the provider.
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
          const status = data.response?.status;
          if (data.details === 'manifestLoadError') {
            playerError = status
              ? `This channel is unavailable from the provider (HTTP ${status}). Try another channel.`
              : 'This channel is unavailable from the provider right now. Try again later or use another channel.';
          } else {
            playerError = 'Network error while loading the stream. Please retry or try another channel.';
          }
          return;
        }
        playerError = 'Playback error: ' + (data.details ?? data.type);
      });
    } else if (isHls && video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = url;
      video.play().catch(() => {});
    } else {
      video.src = url;
      video.play().catch(() => {});
    }
  }
  
  function formatTime(seconds: number): string {
    if (!Number.isFinite(seconds) || seconds < 0) return '0:00';
    const h = Math.floor(seconds / 3600);
    const m = Math.floor((seconds % 3600) / 60);
    const s = Math.floor(seconds % 60);
    return h > 0
      ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
      : `${m}:${String(s).padStart(2, '0')}`;
  }

  // Bitrate calculator state (exponential moving average).
  // Svelte 5 wraps function calls in the template with untrack(), so reading
  // mpvBitrateEma through a getter would never re-render. Keep a reactive
  // formatted string instead and bind the UI to that.
  let mpvBitrateEma = 0;
  let lastCacheBytes = 0;
  let lastCacheTime = 0;
  let bitrateText = '—';
  let bitratePollTimer: ReturnType<typeof setInterval> | null = null;

  $: bitrateText = formatBitrate(mpvBitrateEma);

  function formatBitrate(bytesPerSec: number): string {
    if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return '—';
    const kb = bytesPerSec / 1024;
    if (kb < 1) return `${bytesPerSec.toFixed(0)} B/s`;
    if (kb < 1024) return `${kb.toFixed(0)} kB/s`;
    return `${(kb / 1024).toFixed(1)} MB/s`;
  }

  /// Fold a demuxer-cache-state object into the EMA bitrate.
  function applyCacheState(unknownState: unknown) {
    const state = unknownState as Record<string, unknown> | null;
    if (!state) return;

    // mpv exposes the current network input rate directly (bytes/sec).
    const rawRate = state['raw-input-rate'];
    if (typeof rawRate === 'number' && Number.isFinite(rawRate) && rawRate > 0) {
      mpvBitrateEma = mpvBitrateEma === 0 ? rawRate : mpvBitrateEma * 0.7 + rawRate * 0.3;
      return;
    }

    // Fallback: measure fw-bytes growth over wall-clock time.
    const fwBytes = state['fw-bytes'];
    if (typeof fwBytes !== 'number' || !Number.isFinite(fwBytes)) return;
    const now = performance.now();
    if (lastCacheTime > 0 && fwBytes > lastCacheBytes) {
      const deltaBytes = fwBytes - lastCacheBytes;
      const deltaSec = (now - lastCacheTime) / 1000;
      if (deltaSec > 0.1) {
        const instantRate = deltaBytes / deltaSec;
        mpvBitrateEma = mpvBitrateEma === 0 ? instantRate : mpvBitrateEma * 0.7 + instantRate * 0.3;
      }
    }
    lastCacheBytes = fwBytes;
    lastCacheTime = now;
  }

  function updateMpvBitrate() {
    applyCacheState(mpvRuntime.demuxerCacheState);
  }

  /// Poll the property directly as a fallback in case the IPC property-change
  /// events are not delivered reliably. Cheap: one JSON command per second.
  function startBitratePolling() {
    stopBitratePolling();
    bitratePollTimer = setInterval(async () => {
      if (!mpvRuntime.active || mpvRuntime.eof) return;
      try {
        const state = await mpvGetProperty('demuxer-cache-state');
        applyCacheState(state);
      } catch {
        // mpv may have stopped between ticks; ignore.
      }
    }, 1000);
  }

  function stopBitratePolling() {
    if (bitratePollTimer !== null) {
      clearInterval(bitratePollTimer);
      bitratePollTimer = null;
    }
  }
  
  function handleTimeUpdate() {
    if (!isVod || !videoEl) return;
    displayTime = Math.min(mediaDuration || Infinity, seekOffset + videoEl.currentTime);
  }
  
  function togglePlay() {
    const video = videoEl;
    if (!video) return;
    if (video.paused) {
      video.play().catch(() => {});
    } else {
      video.pause();
    }
  }
  
  function seekTo(time: number) {
    const video = videoEl;
    if (!video || !transcodeBaseUrl || !Number.isFinite(time)) return;
    const target = Math.max(0, Math.min(time, mediaDuration || time));
    if (target < 0.5) {
      seekOffset = 0;
      video.src = transcodeBaseUrl;
    } else {
      seekOffset = target;
      video.src = `${transcodeBaseUrl}?t=${target.toFixed(2)}`;
    }
    displayTime = target;
    video.play().catch(() => {});
  }

  // --- MPV transport controls --------------------------------------------
  async function mpvTogglePause() {
    try {
      if (mpvRuntime.eof) {
        await mpvCommand(['seek', 0, 'absolute']);
        await mpvCommand(['set_property', 'pause', false]);
        mpvRuntime = { ...mpvRuntime, eof: false, paused: false };
        return;
      }
      await mpvCommand(['cycle', 'pause']);
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvSeekTo(time: number) {
    if (!Number.isFinite(time)) return;
    try {
      await mpvCommand(['seek', Math.max(0, time), 'absolute']);
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvSetVolume(value: number) {
    const volume = Math.max(0, Math.min(130, value));
    mpvRuntime = { ...mpvRuntime, volume };
    try {
      await mpvCommand(['set_property', 'volume', volume]);
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvToggleMute() {
    try {
      await mpvCommand(['cycle', 'mute']);
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvToggleFullscreen() {
    const enabled = !mpvRuntime.fullscreen;
    try {
      if (playerEngine === 'mpv' && mpvRuntime.active) {
        // Set the Tauri window fullscreen; the modal expands via CSS and the
        // resize observer repositions the embedded X11 window to fill it.
        await embedFullscreen(enabled);
      } else {
        await mpvCommand(['set_property', 'fullscreen', enabled]);
      }
      mpvRuntime = { ...mpvRuntime, fullscreen: enabled };
      // After the CSS transition, reposition the embedded window to the new
      // (full-screen) stage size.
      await tick();
      requestAnimationFrame(() => {
        const rect = getEmbedRect();
        if (rect) void embedReposition(rect).catch(() => {});
      });
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvToggleOntop() {
    try {
      await mpvCommand(['set_property', 'ontop', !mpvRuntime.ontop]);
    } catch (e) {
      mpvError = String(e);
    }
  }

  async function mpvRestart() {
    if (!playerUrl) return;
    await startMpvPlayback(playerUrl, playerTitle);
  }
  
  function handleVideoError() {
    if (playerError) return;
    // Native playback failed: retry once through the local ffmpeg proxy.
    if (!transcodeFallbackTried && playerUrl && /\.m3u8(\?|$)/i.test(playerUrl)) {
      console.warn('[codec] native video error, retrying through proxy', videoEl?.error);
      fallbackToTranscoding(playerUrl);
      return;
    }
    const err = videoEl?.error;
    playerError = err
      ? `This stream cannot be played in the app (code ${err.code}).`
      : 'This stream cannot be played in the app.';
  }
  
  // Leave the player and bring the channel's own row back into view. A live
  // channel belongs to exactly one category, so open that category (unless it
  // is already loaded), then scroll to the card and flash it briefly.
  async function showCurrentChannelInList() {
    const stream = currentChannelStream;
    if (!stream) return;
    closePlayer();
    // The fixture modal can be open behind the player; it would cover the list.
    selectedFixture = null;
    searchQuery = '';
    lastSearchActive = false;
    vodSearchActive = false;
    seriesSearchActive = false;
    activeCategory = 'live';
    if (!liveStreams.some((s) => s.stream_id === stream.stream_id)) {
      await loadLiveStreams(stream.category_id);
    } else {
      activeView = 'live';
    }
    await tick();
    const card = document.querySelector<HTMLElement>(`[data-stream-id="${stream.stream_id}"]`);
    if (!card) return;
    card.scrollIntoView({ block: 'center', behavior: 'smooth' });
    // Restart the highlight if the button is used repeatedly.
    card.classList.remove('reveal-target');
    void card.offsetWidth;
    card.classList.add('reveal-target');
    window.setTimeout(() => card.classList.remove('reveal-target'), 3000);
  }

  function closePlayer() {
    void stopPlayback();
    forceShowPlayerCursor();
    showPlayer = false;
    playerUrl = '';
    playerTitle = '';
    playerError = '';
    playerStatus = '';
    isTranscodedLive = false;
    playerCodecInfo = null;
    playbackMode = 'native';
    playbackReason = '';
    playbackWarning = '';
    transcodeRestartCount = 0;
    isVod = false;
    mediaDuration = 0;
    seekOffset = 0;
    displayTime = 0;
    transcodeBaseUrl = '';
    isPlaying = false;
    mpvError = '';
    mpvStarting = false;
    mpvRuntime = emptyMpvState();
  }
  
  function getFilteredCategories(categories: Category[]) {
    if (!searchQuery) return categories;
    const query = searchQuery.toLowerCase();
    return categories.filter(c => c.category_name.toLowerCase().includes(query));
  }
  
  function getFilteredStreams(streams: (Stream | VodStream)[]) {
    if (!searchQuery) return streams;
    const query = searchQuery.toLowerCase();
    return streams.filter(s => s.name.toLowerCase().includes(query));
  }
  
  function getCategoryIcon(name: string) {
    const lower = name.toLowerCase();
    if (lower.includes('sport')) return 'sport';
    if (lower.includes('movie') || lower.includes('film') || lower.includes('cinema')) return 'movie';
    if (lower.includes('series') || lower.includes('tv show')) return 'tv';
    if (lower.includes('news')) return 'news';
    if (lower.includes('music')) return 'music';
    if (lower.includes('kid') || lower.includes('cartoon') || lower.includes('animation')) return 'kids';
    if (lower.includes('documentary') || lower.includes('docu')) return 'documentary';
    if (lower.includes('adult') || lower.includes('xxx') || lower.includes('18+')) return 'adult';
    return 'tv';
  }
  
  function getCategoryIconSvg(type: string) {
    const icons: Record<string, string> = {
      sport: '<path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-2 15l-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z"/>',
      movie: '<path d="M18 4l2 4h-3l-2-4h-2l2 4h-3l-2-4H8l2 4H7L5 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2h-4l-2-4h-2z"/>',
      tv: '<path d="M21 8V5c0-1.1-.9-2-2-2H5c-1.1 0-2 .9-2 2v3c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2zm-9 11H4v-3h8v3zm9-7h-8V8h8v4zm0-4H4V8h16v2z"/>',
      news: '<path d="M19 3H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zM9 17H7v-7h2v7zm4 0h-2V7h2v10zm4 0h-2v-4h2v4z"/>',
      music: '<path d="M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z"/>',
      kids: '<path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm-1-13h2v6h-2zm0 8h2v2h-2z"/>',
      documentary: '<path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 17h-2v-2h2v2zm2.07-7.75l-.9.92C13.45 12.9 13 13.5 13 15h-2v-.5c0-1.1.45-2.1 1.17-2.83l1.24-1.24c.37-.36.59-.86.59-1.41 0-1.1-.9-2-2-2s-2 .9-2 2H8c0-2.21 1.79-4 4-4s4 1.79 4 4c0 .88-.36 1.68-.93 2.25z"/>',
      adult: '<path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm-1-13h2v6h-2zm0 8h2v2h-2z"/>'
    };
    return icons[type] || icons.tv;
  }
</script>

<div class="app-container">
  <!-- Sidebar -->
  <aside class="sidebar">
    <div class="sidebar-header">
      <h1 class="sidebar-title">IPTV Player</h1>
      {#if appVersion}
        <span class="app-version">v{appVersion}</span>
      {/if}
    </div>
    
    <nav class="sidebar-nav">
      <div class="nav-section">
        <div class="nav-section-title">Content</div>
        <button 
          class="nav-item" 
          class:active={activeView === 'categories' && activeCategory === 'live'}
          on:click={() => switchView('categories', 'live')}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <rect x="2" y="3" width="20" height="14" rx="2" ry="2"></rect>
            <polyline points="16 21 12 21 8 21"></polyline>
          </svg>
          Live TV
        </button>
        <button 
          class="nav-item" 
          class:active={(activeView === 'categories' && activeCategory === 'vod') || activeView === 'vod'}
          on:click={() => switchView('categories', 'vod')}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <polygon points="23 7 16 12 23 17 23 7"></polygon>
            <rect x="1" y="5" width="15" height="14" rx="2" ry="2"></rect>
          </svg>
          Movies
        </button>
        <button 
          class="nav-item" 
          class:active={(activeView === 'categories' && activeCategory === 'series') || activeView === 'series'}
          on:click={() => switchView('categories', 'series')}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M21 15V5a2 2 0 0 0-2-2H9a2 2 0 0 0-2 2v10"></path>
            <path d="M3 19h18"></path>
            <path d="M9 19v-4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v4"></path>
          </svg>
          Series
        </button>
        <button 
          class="nav-item" 
          class:active={activeView === 'liveFootball'}
          on:click={() => switchView('liveFootball')}
          title={FIXTURE_SPORTS.football.navTitle}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="12" cy="12" r="9"></circle>
            <path d="M12 7.2l4.4 3.2-1.7 5.3H9.3L7.6 10.4 12 7.2z"></path>
            <path d="M12 3v4.2M4.6 9.7l3 .9M19.4 9.7l-3 .9M7.2 19.2l2.4-3.5M16.8 19.2l-2.4-3.5"></path>
          </svg>
          {FIXTURE_SPORTS.football.navLabel}
          {#if liveKeysBySport.football.size > 0}
            <span class="football-nav-count">{liveKeysBySport.football.size}</span>
          {/if}
        </button>
        <button 
          class="nav-item" 
          class:active={activeView === 'liveNba'}
          on:click={() => switchView('liveNba')}
          title={FIXTURE_SPORTS.nba.navTitle}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="12" cy="12" r="9"></circle>
            <path d="M12 3v18M3 12h18"></path>
            <path d="M5.6 5.6c3.3 3.3 3.3 9.5 0 12.8M18.4 5.6c-3.3 3.3-3.3 9.5 0 12.8"></path>
          </svg>
          {FIXTURE_SPORTS.nba.navLabel}
          {#if liveKeysBySport.nba.size > 0}
            <span class="football-nav-count">{liveKeysBySport.nba.size}</span>
          {/if}
        </button>
        <button 
          class="nav-item" 
          class:active={activeView === 'favorites'}
          on:click={() => switchView('favorites')}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
          </svg>
          Favorites
          {#if favorites.length > 0}
            <span class="favorite-count">{favorites.length}</span>
          {/if}
        </button>
      </div>

      <div class="nav-section diff-section">
        <div class="nav-section-title">Insights</div>
        <button
          class="diff-nav-btn"
          class:active={activeView === 'dataDiff'}
          on:click={() => switchView('dataDiff')}
          title="Daily changes in channels, movies and series"
        >
          <span class="diff-nav-icon">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M3 12a9 9 0 0 1 15.5-6.2L21 8"></path>
              <polyline points="21 3 21 8 16 8"></polyline>
              <path d="M21 12a9 9 0 0 1-15.5 6.2L3 16"></path>
              <polyline points="3 21 3 16 8 16"></polyline>
            </svg>
          </span>
          <span class="diff-nav-text">
            <span class="diff-nav-label">Data Changes</span>
            <span class="diff-nav-sub">
              {catalogRefreshing ? 'Checking now...' : catalogData.last_refresh ? `Checked ${catalogData.last_refresh}` : 'Daily catalog diff'}
            </span>
          </span>
          {#if totalChanges > 0}
            <span class="diff-nav-count">{totalChanges}</span>
          {:else if catalogRefreshing}
            <span class="diff-nav-spinner"></span>
          {/if}
        </button>
      </div>

      <div class="nav-section">
        <div class="nav-section-title" style="margin-top:0;">Channel Lists</div>
        {#each channelListNames as listName}
          <button
            class="nav-item"
            class:active={activeView === listName}
            on:click={() => switchView(listName)}
          >
            {#if listName === 'recent'}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="12" cy="12" r="9"></circle>
                <polyline points="12 7 12 12 15.5 14"></polyline>
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="12" cy="12" r="9"></circle>
                <path d="M12 7l3.5 2.5-1.3 4.1H9.8L8.5 9.5 12 7z"></path>
                <path d="M12 3v4M5.5 7.5l3 2M18.5 7.5l-3 2M8.8 18l1.5-4.4M15.2 18l-1.5-4.4M12 21v-4"></path>
              </svg>
            {/if}
            {channelListNavLabels[listName]}
            {#if channelLists[listName].length > 0}
              <span class="favorite-count">{channelLists[listName].length}</span>
            {/if}
          </button>
        {/each}
      </div>
    </nav>
    
    <div class="sidebar-footer">
      <button class="server-config-btn" on:click={openThemeSelector}>
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="12" cy="12" r="10"></circle>
          <path d="M12 6v6l4 2"></path>
        </svg>
        Theme
      </button>
      <button class="server-config-btn" on:click={openConfigModal}>
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="12" cy="12" r="3"></circle>
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path>
        </svg>
        Server Settings
      </button>
    </div>
  </aside>
  
  <!-- Main Content -->
  <main class="main-content">
    <header class="content-header">
      <h2 class="content-title">
        {#if activeView === 'categories'}
          {activeCategory === 'live' ? 'Live TV Categories' : ''}
          {activeCategory === 'vod' ? 'Movie Categories' : ''}
          {activeCategory === 'series' ? 'Series Categories' : ''}
        {:else if activeView === 'live'}
          Live Channels{#if liveCategoryName}<span class="content-title-category">{liveCategoryName}</span>{/if}
        {:else if activeView === 'vod'}
          {vodSearchActive ? 'All Movies' : 'Movies'}
        {:else if activeView === 'series'}
          {seriesSearchActive ? 'All Series' : (selectedSeries ? selectedSeries.name : 'Series')}
        {:else if activeView === 'favorites'}
          Favorite Channels
        {:else if activeView === 'dataDiff'}
          Data Changes
        {:else if activeView === 'liveFootball'}
          {FIXTURE_SPORTS.football.navLabel}
        {:else if activeView === 'liveNba'}
          {FIXTURE_SPORTS.nba.navLabel}
        {:else if isChannelListView(activeView)}
          {channelListLabel} Channels
        {:else if activeView === 'search'}
          Search Results
        {/if}
      </h2>
      <div class="content-actions">
        {#if activeView !== 'dataDiff' && !isFixtureView}
        <div class="search-container">
          <svg class="search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="11" cy="11" r="8"></circle>
            <polygon points="21 21 16.65 16.65"></polygon>
          </svg>
          <input 
            type="text" 
            class="search-input" 
            placeholder={searchPlaceholder}
            bind:value={searchQuery}
            on:focus={ensureSearchDataLoaded}
            on:input={ensureSearchDataLoaded}
            on:keydown.escape={clearSearch}
          />
          {#if searchQuery}
            <button class="clear-search-btn" on:click={clearSearch} aria-label="Clear search">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <line x1="6" y1="6" x2="18" y2="18"></line>
                <line x1="18" y1="6" x2="6" y2="18"></line>
              </svg>
            </button>
          {/if}
        </div>
        {/if}
      </div>
    </header>
    
    <div class="content-body" bind:this={contentBodyEl}>
      {#if loading}
        <div class="loading-spinner">
          <div class="spinner"></div>
        </div>
      {:else if error}
        <div class="empty-state">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="12" cy="12" r="10"></circle>
            <line x1="15" y1="9" x2="9" y2="15"></line>
            <line x1="9" y1="9" x2="15" y2="15"></line>
          </svg>
          <p>{error}</p>
          <button class="btn btn-primary" on:click={loadAllCategories}>Retry</button>
        </div>
      {:else if activeView === 'search'}
        {#if searchLoading && !allLiveStreams.length}
          <div class="loading-spinner">
            <div class="spinner"></div>
          </div>
          <p style="text-align:center;color:var(--text-secondary);font-size:0.85rem;">Loading all channels for search...</p>
        {:else if searchLoadError && !allLiveStreams.length}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="12" cy="12" r="10"></circle>
              <line x1="15" y1="9" x2="9" y2="15"></line>
              <line x1="9" y1="9" x2="15" y2="15"></line>
            </svg>
            <p>{searchLoadError}</p>
            <button class="btn btn-primary" on:click={loadAllLiveStreams}>Retry</button>
          </div>
        {:else if filteredAllStreams.length > 0}
          <div class="stream-grid">
            {#each filteredAllStreams as stream}
              <div 
                class="stream-card" 
                data-stream-id={stream.stream_id}
                role="button"
                tabindex="0"
                aria-label={stream.name}
                on:click={() => playLiveStream(stream)}
                on:keydown={(e) => handleCardKeydown(e, () => playLiveStream(stream))}
                on:mouseenter={(e) => showTooltip(stream.name, e.currentTarget)}
                on:mouseleave={hideTooltip}
              >
                <div class="stream-thumbnail">
                  {#if stream.stream_icon}
                    <img src={stream.stream_icon} alt={stream.name} loading="lazy" decoding="async" />
                  {:else}
                    <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                      <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                        <rect x="2" y="3" width="20" height="14" rx="2" ry="2"></rect>
                        <polyline points="16 21 12 21 8 21"></polyline>
                      </svg>
                    </div>
                  {/if}
                  <button 
                    class="favorite-btn"
                    class:is-favorite={favoriteIds.has(stream.stream_id)}
                    title={favoriteIds.has(stream.stream_id) ? 'Remove from favorites' : 'Add to favorites'}
                    on:click|stopPropagation={() => toggleFavorite(stream)}
                  >
                    <svg viewBox="0 0 24 24" fill={favoriteIds.has(stream.stream_id) ? 'currentColor' : 'none'} stroke="currentColor" stroke-width="2">
                      <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
                    </svg>
                  </button>
                  <div class="play-overlay">
                    <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                  </div>
                </div>
                <div class="stream-info">
                  <div class="stream-name">{stream.name}</div>
                  <div class="stream-type">Live TV</div>
                </div>
              </div>
            {/each}
          </div>
          <p style="color:var(--text-secondary);font-size:0.85rem;margin-top:16px;">{filteredAllStreams.length} channel(s) found</p>
        {:else if searchQuery.trim()}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="11" cy="11" r="8"></circle>
              <polygon points="21 21 16.65 16.65"></polygon>
            </svg>
            <p>No channels found for "{searchQuery}"</p>
          </div>
        {/if}
      {:else if activeView === 'dataDiff'}
        <div class="diff-view">
          <div class="diff-toolbar">
            <div class="diff-toolbar-info">
              <span class="diff-status-dot" class:busy={catalogRefreshing}></span>
              <div>
                <strong>
                  {catalogRefreshing
                    ? 'Refreshing catalog...'
                    : catalogData.last_refresh
                      ? `Last check: ${catalogData.last_refresh}`
                      : 'No catalog check yet'}
                </strong>
                <small>
                  {#if activeReport && !activeReport.baseline}
                    Compared with {activeReport.previous_date || 'previous snapshot'} · checked {activeReport.checked_at} UTC
                  {:else if activeReport}
                    Baseline created {activeReport.date} · changes appear after the next daily check
                  {:else}
                    The first check creates a baseline; later checks show what changed
                  {/if}
                </small>
              </div>
            </div>
            <button
              class="btn btn-secondary diff-refresh-btn"
              disabled={catalogRefreshing || !serverConfig}
              on:click={() => void refreshCatalogWithRetry(true)}
            >
              {catalogRefreshing ? 'Checking...' : 'Refresh now'}
            </button>
          </div>

          {#if catalogError}
            <div class="diff-error">
              {catalogError}
              {#if catalogRetryPending}
                <span class="diff-retry-note">Retrying automatically in 1 minute…</span>
              {/if}
            </div>
          {/if}

          {#if catalogLoading && !catalogData.reports.length}
            <div class="loading-spinner">
              <div class="spinner"></div>
            </div>
          {:else if !catalogData.reports.length}
            <div class="empty-state">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M3 12a9 9 0 0 1 15.5-6.2L21 8"></path>
                <polyline points="21 3 21 8 16 8"></polyline>
                <path d="M21 12a9 9 0 0 1-15.5 6.2L3 16"></path>
                <polyline points="3 21 3 16 8 16"></polyline>
              </svg>
              <p>No catalog checks yet</p>
              <p style="font-size:0.85rem;color:var(--text-secondary);">
                Data is checked automatically once a day, on launch and while the app is open.
              </p>
              {#if serverConfig && !catalogRefreshing}
                <button class="btn btn-primary" on:click={() => void refreshCatalogWithRetry(true)}>Check now</button>
              {/if}
            </div>
          {:else}
            <div class="diff-tabs" role="tablist" aria-label="Catalog type">
              <button class:active={dataDiffTab === 'channels'} on:click={() => dataDiffTab = 'channels'}>
                Channels <span>{catalogData.reports[0].totals.channels}</span>
              </button>
              <button class:active={dataDiffTab === 'movies'} on:click={() => dataDiffTab = 'movies'}>
                Movies <span>{catalogData.reports[0].totals.movies}</span>
              </button>
              <button class:active={dataDiffTab === 'series'} on:click={() => dataDiffTab = 'series'}>
                Series <span>{catalogData.reports[0].totals.series}</span>
              </button>
            </div>

            <div class="diff-date-row">
              <span class="diff-date-label">Check dates</span>
              <div class="diff-date-chips">
                {#each catalogData.reports as report}
                  <button
                    class="diff-date-chip"
                    class:active={activeReport?.date === report.date}
                    on:click={() => selectedReportDate = report.date}
                  >
                    {report.date}{#if report.baseline} · baseline{/if}
                  </button>
                {/each}
              </div>
            </div>

            {#if activeReport?.baseline}
              <div class="diff-note">
                This is the first snapshot for the current server ({activeReport.date}). Nothing is
                reported as changed yet; the next daily check will compare against it.
              </div>
            {/if}

            <div class="diff-columns">
              <section class="diff-column added">
                <h3>
                  <span class="diff-marker plus">+</span>
                  Added ({activeKindDiff.added.length})
                </h3>
                {#if activeKindDiff.added.length}
                  <div class="diff-items">
                    {#each activeKindDiff.added as item (item.id)}
                      <div class="diff-item">
                        <div class="diff-item-name">{item.name}</div>
                        <div class="diff-item-meta">
                          <span>{item.category || 'Uncategorized'}</span>
                          {#if item.provider_date}
                            <span>Provider date: {item.provider_date}</span>
                          {/if}
                          <span>Detected: {item.detected_at}</span>
                        </div>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <p class="diff-empty">No additions in this check.</p>
                {/if}
              </section>
              <section class="diff-column dropped">
                <h3>
                  <span class="diff-marker minus">−</span>
                  Dropped ({activeKindDiff.dropped.length})
                </h3>
                {#if activeKindDiff.dropped.length}
                  <div class="diff-items">
                    {#each activeKindDiff.dropped as item (item.id)}
                      <div class="diff-item">
                        <div class="diff-item-name">{item.name}</div>
                        <div class="diff-item-meta">
                          <span>{item.category || 'Uncategorized'}</span>
                          {#if item.provider_date}
                            <span>Provider date: {item.provider_date}</span>
                          {/if}
                          <span>Detected: {item.detected_at}</span>
                        </div>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <p class="diff-empty">No removals in this check.</p>
                {/if}
              </section>
            </div>
          {/if}
        </div>
      {:else if isFixtureView}
        {#if feed.loading}
          <div class="loading-spinner">
            <div class="spinner"></div>
          </div>
        {:else if feed.error}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="12" cy="12" r="10"></circle>
              <line x1="15" y1="9" x2="9" y2="15"></line>
              <line x1="9" y1="9" x2="15" y2="15"></line>
            </svg>
            <p>{feed.error}</p>
            <button class="btn btn-primary" on:click={() => void loadSchedule(activeSport, true)}>Retry</button>
          </div>
        {:else if fixtureSections.length === 0}
          <div class="empty-state">
            {#if activeSport === 'nba'}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="12" cy="12" r="9"></circle>
                <path d="M12 3v18M3 12h18"></path>
                <path d="M5.6 5.6c3.3 3.3 3.3 9.5 0 12.8M18.4 5.6c-3.3 3.3-3.3 9.5 0 12.8"></path>
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="12" cy="12" r="9"></circle>
                <path d="M12 7.2l4.4 3.2-1.7 5.3H9.3L7.6 10.4 12 7.2z"></path>
                <path d="M12 3v4.2M4.6 9.7l3 .9M19.4 9.7l-3 .9"></path>
              </svg>
            {/if}
            <p>{FIXTURE_SPORTS[activeSport].emptyMessage}</p>
            <button class="btn btn-secondary" on:click={() => void loadSchedule(activeSport, true)}>Refresh</button>
          </div>
        {:else}
          <div class="football-view">
            <div class="football-toolbar">
              <div class="diff-toolbar-info">
                <span class="diff-status-dot"></span>
                <div>
                  <strong>
                    {visibleFixtures.length} match(es)
                    {activeSport === 'nba' ? 'today and tomorrow' : 'today'}
                  </strong>
                  <small>
                    {#if feed.schedule.source_updated}
                      Source updated {feed.schedule.source_updated}
                    {:else}
                      Times shown in your local timezone
                    {/if}
                  </small>
                </div>
              </div>
              <button
                class="btn btn-secondary diff-refresh-btn"
                disabled={feed.loading}
                on:click={() => void loadSchedule(activeSport, true)}
              >
                {feed.loading ? 'Refreshing...' : 'Refresh'}
              </button>
            </div>

            {#each fixtureSections as section, index (section.competition)}
              <section class="football-group">
                <h3 class="football-group-title" class:football-live-title={section.live}>
                  {#if section.live}
                    <span class="football-live on" aria-hidden="true"></span>
                    Live now ({section.fixtures.length})
                  {:else}
                    {section.competition}
                  {/if}
                </h3>
                <div class="football-list">
                  {#each section.fixtures as fixture}
                    {@const isLive = liveFixtureKeys.has(fixtureKey(fixture))}
                    <button
                      type="button"
                      class="football-row"
                      class:live={isLive}
                      on:click={() => selectFixture(fixture)}
                    >
                      <span
                        class="football-live"
                        class:on={isLive}
                        role={isLive ? 'img' : undefined}
                        aria-label={isLive ? 'Live' : undefined}
                        title={isLive ? 'Live' : undefined}
                      ></span>
                      <span class="football-time">{formatKickOff(fixture.timestamp, now)}</span>
                      {#if section.live}
                        <!-- Live matches were lifted out of their competition
                             group, so they spell the league out here. Grouped
                             rows keep their own header and start at the left. -->
                        <span class="football-comp">{fixture.competition}</span>
                      {/if}
                      <span class="football-teams">
                        <span class="football-team home">{fixture.home}</span>
                        <span class="football-vs">v</span>
                        <span class="football-team away">{fixture.away}</span>
                      </span>
                      <span class="football-rowmeta">
                        <span class="football-chcount" title="{fixture.channels.length} channel(s)">
                          {fixture.channels.length}
                        </span>
                        <svg class="football-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                          <polyline points="9 18 15 12 9 6"></polyline>
                        </svg>
                      </span>
                    </button>
                  {/each}
                </div>
              </section>
              {#if section.live && index < fixtureSections.length - 1}
                <hr class="football-separator" />
              {/if}
            {/each}
          </div>
        {/if}
      {:else if activeView === 'categories'}
        <div class="category-grid">
          {#each (activeCategory === 'live' ? getFilteredCategories(liveCategories) : 
                   activeCategory === 'vod' ? getFilteredCategories(vodCategories) : 
                   getFilteredCategories(seriesCategories)) as category}
            <div 
              class="category-card" 
              role="button"
              tabindex="0"
              aria-label={category.category_name}
              on:click={() => {
                    if (activeCategory === 'live') loadLiveStreams(category.category_id);
                    else if (activeCategory === 'vod') loadVodStreams(category.category_id);
                    else loadSeriesStreams(category.category_id);
                  }}
              on:keydown={(e) => handleCardKeydown(e, () => {
                    if (activeCategory === 'live') loadLiveStreams(category.category_id);
                    else if (activeCategory === 'vod') loadVodStreams(category.category_id);
                    else loadSeriesStreams(category.category_id);
                  })}
              on:mouseenter={(e) => showTooltip(category.category_name, e.currentTarget)}
              on:mouseleave={hideTooltip}
            >
              <div class="category-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  {#snippet icon()}
                    {@html getCategoryIconSvg(getCategoryIcon(category.category_name))}
                  {/snippet}
                  {@render icon()}
                </svg>
              </div>
              <span class="category-name">{category.category_name}</span>
            </div>
          {/each}
        </div>
      {:else if activeView === 'live'}
        <div class="stream-grid">
          {#each getFilteredStreams(liveStreams) as stream}
            <div 
              class="stream-card" 
              data-stream-id={stream.stream_id}
              role="button"
              tabindex="0"
              aria-label={stream.name}
              on:click={() => playLiveStream(stream)}
              on:keydown={(e) => handleCardKeydown(e, () => playLiveStream(stream))}
              on:mouseenter={(e) => showTooltip(stream.name, e.currentTarget)}
              on:mouseleave={hideTooltip}
            >
              <div class="stream-thumbnail">
                {#if stream.stream_icon}
                  <img src={stream.stream_icon} alt={stream.name} loading="lazy" decoding="async" />
                {:else}
                  <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                    <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                      <rect x="2" y="3" width="20" height="14" rx="2" ry="2"></rect>
                      <polyline points="16 21 12 21 8 21"></polyline>
                    </svg>
                  </div>
                {/if}
                <button 
                  class="favorite-btn"
                  class:is-favorite={favoriteIds.has(stream.stream_id)}
                  title={favoriteIds.has(stream.stream_id) ? 'Remove from favorites' : 'Add to favorites'}
                  on:click|stopPropagation={() => toggleFavorite(stream)}
                >
                  <svg viewBox="0 0 24 24" fill={favoriteIds.has(stream.stream_id) ? 'currentColor' : 'none'} stroke="currentColor" stroke-width="2">
                    <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
                  </svg>
                </button>
                <div class="play-overlay">
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                </div>
              </div>
              <div class="stream-info">
                <div class="stream-name">{stream.name}</div>
                <div class="stream-type">Live TV</div>
              </div>
            </div>
          {/each}
        </div>
        {#if liveStreams.length === 0}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <rect x="2" y="3" width="20" height="14" rx="2" ry="2"></rect>
              <polyline points="16 21 12 21 8 21"></polyline>
            </svg>
            <p>No live channels found</p>
          </div>
        {/if}
      {:else if activeView === 'vod'}
        <div class="stream-grid">
          {#each filteredVodStreams as stream}
            <div 
              class="stream-card" 
              role="button"
              tabindex="0"
              aria-label={stream.name}
              on:click={() => playVodStream(stream)}
              on:keydown={(e) => handleCardKeydown(e, () => playVodStream(stream))}
              on:mouseenter={(e) => showTooltip(stream.name, e.currentTarget)}
              on:mouseleave={hideTooltip}
            >
              <div class="stream-thumbnail poster">
                {#if stream.stream_icon}
                  <img src={stream.stream_icon} alt={stream.name} loading="lazy" decoding="async" />
                {:else}
                  <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                    <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                      <polygon points="23 7 16 12 23 17 23 7"></polygon>
                      <rect x="1" y="5" width="15" height="14" rx="2" ry="2"></rect>
                    </svg>
                  </div>
                {/if}
                <div class="play-overlay">
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                </div>
              </div>
              <div class="stream-info">
                <div class="stream-name">{stream.name}</div>
                <div class="stream-type">Movie · {stream.container_extension.toUpperCase()}</div>
              </div>
            </div>
          {/each}
        </div>
        {#if filteredVodStreams.length === 0}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polygon points="23 7 16 12 23 17 23 7"></polygon>
              <rect x="1" y="5" width="15" height="14" rx="2" ry="2"></rect>
            </svg>
            {#if vodSearchLoadError}
              <p style="color:var(--accent);">{vodSearchLoadError}</p>
            {:else if vodSearchLoading}
              <p>Loading all movies...</p>
            {:else if searchQuery.trim()}
              <p>No movies match "{searchQuery}"</p>
              <p style="font-size:0.85rem;color:var(--text-secondary);">Clear the search to see all movies.</p>
            {:else}
              <p>No movies found</p>
            {/if}
          </div>
        {/if}
      {:else if activeView === 'series'}
        {#if selectedSeries && !seriesSearchActive}
          <!-- Series Detail View -->
          <div style="display:flex;gap:24px;margin-bottom:24px;">
            {#if selectedSeries.cover}
              <img src={selectedSeries.cover} alt={selectedSeries.name} style="width:200px;height:300px;object-fit:contain;border-radius:12px;background:var(--bg-tertiary);" />
            {:else}
              <div style="width:200px;height:300px;border-radius:12px;background:var(--bg-tertiary);display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                <svg width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                  <path d="M21 15V5a2 2 0 0 0-2-2H9a2 2 0 0 0-2 2v10"></path>
                  <path d="M3 19h18"></path>
                  <path d="M9 19v-4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v4"></path>
                </svg>
              </div>
            {/if}
            <div style="flex:1;max-width:600px;">
              <h2 style="font-size:1.5rem;margin-bottom:8px;">{selectedSeries.name}</h2>
              {#if selectedSeries.genre}
                <p style="color:var(--text-secondary);margin-bottom:8px;">{selectedSeries.genre}</p>
              {/if}
              {#if selectedSeries.release_date}
                <p style="color:var(--text-secondary);margin-bottom:8px;">Released: {selectedSeries.release_date}</p>
              {/if}
              {#if selectedSeries.plot}
                <p style="line-height:1.6;color:var(--text-primary);">{selectedSeries.plot}</p>
              {/if}
              {#if selectedSeries.cast}
                <p style="margin-top:12px;color:var(--text-secondary);"><strong>Cast:</strong> {selectedSeries.cast}</p>
              {/if}
              {#if selectedSeries.director}
                <p style="color:var(--text-secondary);"><strong>Director:</strong> {selectedSeries.director}</p>
              {/if}
            </div>
          </div>
          
          <h3 style="margin-bottom:16px;">Episodes</h3>
          <div class="episode-list">
            {#each Object.entries(filteredSeriesEpisodes) as [season, episodes]}
              <div style="margin-bottom:16px;">
                <h4 style="color:var(--text-secondary);font-size:0.85rem;text-transform:uppercase;letter-spacing:0.05em;margin-bottom:8px;">Season {season}</h4>
                {#each episodes as episode}
                  <div
                    class="episode-item"
                    role="button"
                    tabindex="0"
                    aria-label={episode.title}
                    on:click={() => playEpisode(episode, selectedSeries.name)}
                    on:keydown={(e) => handleCardKeydown(e, () => playEpisode(episode, selectedSeries.name))}
                  >
                    <div class="episode-number">E{episode.episode_num}</div>
                    <div class="episode-details">
                      <div class="episode-title">{episode.title}</div>
                      <div class="episode-meta">{episode.duration} · {episode.released}</div>
                    </div>
                    <div class="episode-play">
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                    </div>
                  </div>
                {/each}
              </div>
            {/each}
          </div>
          {#if Object.keys(filteredSeriesEpisodes).length === 0}
            <div class="empty-state">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M3 19h18"></path><path d="M21 5H3v14h18z"></path>
              </svg>
              {#if searchQuery.trim()}
                <p>No episodes match "{searchQuery}"</p>
                <p style="font-size:0.85rem;color:var(--text-secondary);">Clear the search to see all episodes.</p>
              {:else}
                <p>No episodes found</p>
              {/if}
            </div>
          {/if}
        {:else}
          <!-- Series Grid -->
          <div class="series-grid">
            {#each filteredSeriesStreams as series}
              <div 
                class="series-card" 
                role="button"
                tabindex="0"
                aria-label={series.name}
                on:click={() => loadSeriesInfo(series)}
                on:keydown={(e) => handleCardKeydown(e, () => loadSeriesInfo(series))}
                on:mouseenter={(e) => showTooltip(series.name, e.currentTarget)}
                on:mouseleave={hideTooltip}
              >
                <div class="series-poster">
                  {#if series.cover}
                    <img src={series.cover} alt={series.name} loading="lazy" decoding="async" />
                  {:else}
                    <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                      <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                        <path d="M21 15V5a2 2 0 0 0-2-2H9a2 2 0 0 0-2 2v10"></path>
                        <path d="M3 19h18"></path>
                        <path d="M9 19v-4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v4"></path>
                      </svg>
                    </div>
                  {/if}
                </div>
                <div class="series-info">
                  <div class="series-name">{series.name}</div>
                  <div class="series-meta">
                    {#if series.genre}<span>{series.genre}</span>{/if}
                    {#if series.release_date}<span>{series.release_date.split('-')[0]}</span>{/if}
                  </div>
                </div>
              </div>
            {/each}
          </div>
          {#if filteredSeriesStreams.length === 0}
            <div class="empty-state">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M21 15V5a2 2 0 0 0-2-2H9a2 2 0 0 0-2 2v10"></path>
                <path d="M3 19h18"></path>
                <path d="M9 19v-4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v4"></path>
              </svg>
              {#if seriesSearchLoadError}
                <p style="color:var(--accent);">{seriesSearchLoadError}</p>
              {:else if seriesSearchLoading}
                <p>Loading all series...</p>
              {:else if searchQuery.trim()}
                <p>No series match "{searchQuery}"</p>
                <p style="font-size:0.85rem;color:var(--text-secondary);">Clear the search to see all series.</p>
              {:else}
                <p>No series found</p>
              {/if}
            </div>
          {/if}
        {/if}
      {:else if activeView === 'favorites'}
        {#if filteredFavorites.length > 0}
          <div class="stream-grid">
            {#each filteredFavorites as fav}
              <div 
                class="stream-card" 
                role="button"
                tabindex="0"
                aria-label={fav.name}
                on:click={() => playFavorite(fav)}
                on:keydown={(e) => handleCardKeydown(e, () => playFavorite(fav))}
                on:mouseenter={(e) => showTooltip(fav.name, e.currentTarget)}
                on:mouseleave={hideTooltip}
              >
                <div class="stream-thumbnail">
                  {#if fav.stream_icon}
                    <img src={fav.stream_icon} alt={fav.name} loading="lazy" decoding="async" />
                  {:else}
                    <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                      <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                        <rect x="2" y="3" width="20" height="14" rx="2" ry="2"></rect>
                        <polyline points="16 21 12 21 8 21"></polyline>
                      </svg>
                    </div>
                  {/if}
                  <button 
                    class="favorite-btn is-favorite"
                    title="Remove from favorites"
                    on:click|stopPropagation={() => toggleFavoriteById(fav.stream_id)}
                  >
                    <svg viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2">
                      <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
                    </svg>
                  </button>
                  <div class="play-overlay">
                    <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                  </div>
                </div>
                <div class="stream-info">
                  <div class="stream-name">{fav.name}</div>
                  <div class="stream-type">Live TV · Favorite</div>
                </div>
              </div>
            {/each}
          </div>
        {:else}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
            </svg>
            {#if searchQuery.trim()}
              <p>No favorites match "{searchQuery}"</p>
              <p style="font-size:0.85rem;color:var(--text-secondary);">Clear the search to see all favorites.</p>
            {:else}
              <p>No favorite channels yet</p>
              <p style="font-size:0.85rem;color:var(--text-secondary);">Click the star on any live channel to add it here.</p>
            {/if}
          </div>
        {/if}
      {:else if isChannelListView(activeView)}
        {#if filteredChannelList.length > 0}
          <div class="stream-grid">
            {#each filteredChannelList as ch}
              <div 
                class="stream-card" 
                role="button"
                tabindex="0"
                aria-label={ch.name}
                on:click={() => playFavorite(ch)}
                on:keydown={(e) => handleCardKeydown(e, () => playFavorite(ch))}
                on:mouseenter={(e) => showTooltip(ch.name, e.currentTarget)}
                on:mouseleave={hideTooltip}
              >
                <div class="stream-thumbnail">
                  {#if ch.stream_icon}
                    <img src={ch.stream_icon} alt={ch.name} loading="lazy" decoding="async" />
                  {:else}
                    <div style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;color:var(--text-secondary);">
                      <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                        <circle cx="12" cy="12" r="10"></circle>
                        <path d="M12 2a10 10 0 0 0 0 20"></path>
                        <path d="M2 12h20"></path>
                      </svg>
                    </div>
                  {/if}
                  <div class="play-overlay">
                    <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                  </div>
                </div>
                <div class="stream-info">
                  <div class="stream-name">{ch.name}</div>
                  <div class="stream-type">Live TV · {channelListLabel}</div>
                </div>
              </div>
            {/each}
          </div>
        {:else}
          <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="12" cy="12" r="10"></circle>
              <path d="M12 2a10 10 0 0 0 0 20"></path>
              <path d="M2 12h20"></path>
            </svg>
            {#if searchQuery.trim()}
              <p>No {channelListLabel} channels match "{searchQuery}"</p>
              <p style="font-size:0.85rem;color:var(--text-secondary);">Clear the search to see all {channelListLabel} channels.</p>
            {:else}
              <p>No {channelListLabel} channels yet</p>
            {/if}
          </div>
        {/if}
      {/if}
    </div>
  </main>
</div>

<!-- Tooltip -->
{#if tooltipVisible && tooltipTarget}
  <div 
    class="custom-tooltip"
    use:tooltipPosition={tooltipTarget}
  >
    {tooltipText}
  </div>
{/if}

<!-- Config Modal -->
{#if showConfigModal}
  <div
    class="modal-overlay"
    role="presentation"
    on:click={(e) => {
      if (e.target === e.currentTarget) showConfigModal = false;
    }}
  >
    <div class="modal" role="dialog" aria-modal="true" aria-label="Server Configuration" tabindex="-1">
      <h3 class="modal-title">Server Configuration</h3>
      <div class="form-group">
        <label class="form-label" for="config-url">Server URL</label>
        <input id="config-url" type="text" class="form-input" placeholder="http://zertytv.ink" bind:value={configForm.url} />
      </div>
      <div class="form-group">
        <label class="form-label" for="config-username">Username</label>
        <input id="config-username" type="text" class="form-input" placeholder="yrAWHNJy" bind:value={configForm.username} />
      </div>
      <div class="form-group">
        <label class="form-label" for="config-password">Password</label>
        <input id="config-password" type="password" class="form-input" placeholder="q4e3ZPk" bind:value={configForm.password} />
      </div>
      {#if configError}
        <p style="color: var(--accent); font-size: 0.85rem; margin-bottom: 12px;">{configError}</p>
      {/if}
      <div class="modal-actions">
        <button class="btn btn-secondary" on:click={() => showConfigModal = false}>Cancel</button>
        <button class="btn btn-primary" on:click={saveConfig}>Save & Connect</button>
      </div>
    </div>
  </div>
{/if}

<!-- Theme Selector Modal -->
{#if showThemeSelector}
  <ThemeSelector onClose={() => showThemeSelector = false} />
{/if}

<!-- Fixture channels: the LiveOnSat list for one match -->
{#if selectedFixture}
  <div
    class="modal-overlay"
    role="presentation"
    on:click={(e) => {
      // Only a click on the backdrop itself dismisses; clicks inside the
      // dialog bubble up to here and must not close it.
      if (e.target === e.currentTarget) selectedFixture = null;
    }}
  >
    <div
      class="modal football-channels-modal"
      use:focusOnMount
      role="dialog"
      aria-modal="true"
      tabindex="-1"
      aria-label="Channels showing {selectedFixture.home} v {selectedFixture.away}"
    >
      <div class="football-channels-head">
        <div>
          <h3 class="modal-title">
            {selectedFixture.home}
            <span class="football-vs">v</span>
            {selectedFixture.away}
          </h3>
          <p class="football-channels-sub">
            {selectedFixture.competition}
            <span class="football-channels-dot">·</span>
            {formatKickOff(selectedFixture.timestamp, now)}
            {#if liveKeysBySport[selectedSport].has(fixtureKey(selectedFixture))}
              <span class="football-channels-live">
                <span class="football-live on"></span>
                Live
              </span>
            {/if}
          </p>
        </div>
        <button
          class="football-channels-close"
          on:click={() => (selectedFixture = null)}
          aria-label="Close"
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <line x1="18" y1="6" x2="6" y2="18"></line>
            <line x1="6" y1="6" x2="18" y2="18"></line>
          </svg>
        </button>
      </div>

      {#if selectedFixture.channels.length === 0}
        <p class="football-channels-empty">No channels listed for this match.</p>
      {:else}
        <p class="football-channels-count">
          {selectedFixture.channels.length} channel(s) listed by LiveOnSat
        </p>
        <div class="football-channels-list">
          {#each selectedFixture.channels as channel, index (index)}
            <div class="football-channel">
              <span class="football-channel-name">{channel.name}</span>
              {#if fixtureMatchLoading}
                <span class="football-channel-matches loading" aria-hidden="true">
                  <span class="football-channel-match-dot"></span>
                </span>
              {:else if fixtureMatches[index]?.length}
                <!-- Probable streams from our own list; FHD first. Click plays. -->
                <span
                  class="football-channel-matches"
                  role="group"
                  aria-label="Playable streams for {channel.name}"
                >
                  {#each fixtureMatches[index] as match, matchIndex (match.stream_id)}
                    <button
                      class="football-channel-match"
                      class:first={matchIndex === 0}
                      class:fhd={match.quality === 'fhd'}
                      on:click={() => playFixtureMatch(index, match)}
                      title="Play {match.name} ({match.quality.toUpperCase()})"
                      aria-label="Play {match.name}"
                    >
                      {#if match.stream_icon}
                        <img src={match.stream_icon} alt="" loading="lazy" />
                      {:else}
                        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                          <polygon points="8 5 20 12 8 19 8 5"></polygon>
                        </svg>
                      {/if}
                    </button>
                  {/each}
                </span>
              {/if}
              <span class="football-channel-kind {channel.kind}">
                {channelKindLabel(channel.kind)}
              </span>
              {#if channel.url}
                <button
                  class="football-channel-open"
                  on:click={() => void openUrl(channel.url)}
                  title="Open {channel.name} website"
                  aria-label="Open {channel.name} website"
                >
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path>
                    <polyline points="15 3 21 3 21 9"></polyline>
                    <line x1="10" y1="14" x2="21" y2="3"></line>
                  </svg>
                </button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      <div class="modal-actions">
        <button class="btn btn-secondary" on:click={() => (selectedFixture = null)}>Close</button>
      </div>
    </div>
  </div>
{/if}

<!-- Player Modal -->
{#if showPlayer}
  <div
    class="player-modal-overlay"
    class:cursor-hidden={playerCursorHidden}
    class:engine-mpv={playerEngine === 'mpv'}
    class:fullscreen={mpvRuntime.fullscreen}
    role="presentation"
    on:mousemove={revealPlayerCursor}
    on:click={(e) => {
      // Only a backdrop click closes the player; clicks inside must not.
      if (e.target === e.currentTarget) closePlayer();
    }}
  >
    <div
      class="player-modal"
      class:engine-mpv={playerEngine === 'mpv'}
      class:fullscreen={mpvRuntime.fullscreen}
      role="dialog"
      aria-modal="true"
      aria-label="Video player"
      tabindex="-1"
    >
      <div class="player-header">
        <div class="player-heading">
          {#if canSwitchChannel()}
            <button 
              class="player-nav-btn player-nav-prev" 
              title="Previous channel (ArrowLeft/ArrowUp)"
              on:click={playPrevChannel}
              aria-label="Previous channel"
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <polyline points="15 18 9 12 15 6"></polyline>
              </svg>
            </button>
          {/if}
          <h3 class="player-title">{playerTitle}</h3>
          {#if canSwitchChannel()}
            <button 
              class="player-nav-btn player-nav-next" 
              title="Next channel (ArrowRight/ArrowDown)"
              on:click={playNextChannel}
              aria-label="Next channel"
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <polyline points="9 18 15 12 9 6"></polyline>
              </svg>
            </button>
          {/if}
          {#if playerEngine === 'mpv'}
            <span class="player-codec-badge">
              {mpvRuntime.videoCodec ? mpvRuntime.videoCodec.toUpperCase() : 'MPV'}
              {#if mpvRuntime.videoHeight > 0}{mpvRuntime.videoHeight}p{/if}
            </span>
            {#if mpvRuntime.videoHeight > 0}
              <span class="player-badge player-badge-resolution player-badge-{mpvRuntime.resolution}">
                {getResolutionLabel(mpvRuntime.resolution)}
              </span>
            {/if}
            <span class="player-bitrate" title="Current download bitrate">
              <span class="bitrate-label">BITRATE</span>
              {bitrateText}
            </span>
          {:else if playerCodecInfo}
            <span
              class="player-codec-badge"
              class:badge-remux={playbackMode === 'remux'}
              class:badge-transcode={playbackMode === 'transcode'}
              title={playbackReason}
            >
              {playerCodecInfo.has_video ? (playerCodecInfo.video_codec || 'video').toUpperCase() : 'AUDIO'}
              {#if playerCodecInfo.height > 0}{playerCodecInfo.height}p{/if}
            </span>
            {#if playerCodecInfo.height > 0}
              <span class="player-badge player-badge-resolution player-badge-{getResolution(playerCodecInfo.height)}">
                {getResolutionLabel(getResolution(playerCodecInfo.height))}
              </span>
            {/if}
          {/if}
        </div>
        <div class="player-header-actions">
          {#if currentChannelStream}
            <button
              class="player-show-channel"
              title="Close player and show this channel in its category"
              aria-label="Show channel in its category"
              on:click={showCurrentChannelInList}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <line x1="9" y1="6" x2="21" y2="6"></line>
                <line x1="9" y1="12" x2="21" y2="12"></line>
                <line x1="9" y1="18" x2="21" y2="18"></line>
                <circle cx="4" cy="6" r="1.5"></circle>
                <circle cx="4" cy="12" r="1.5"></circle>
                <circle cx="4" cy="18" r="1.5"></circle>
              </svg>
            </button>
          {/if}
          {#if playerEngine === 'mpv' && mpvRuntime.active}
            <button
              class="player-float-fullscreen"
              class:active={mpvRuntime.fullscreen}
              title={mpvRuntime.fullscreen ? 'Exit fullscreen (Esc)' : 'Fullscreen'}
              on:click={mpvToggleFullscreen}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                {#if mpvRuntime.fullscreen}
                  <path d="M8 3v3a2 2 0 0 1-2 2H3"></path>
                  <path d="M21 8h-3a2 2 0 0 1-2-2V3"></path>
                  <path d="M3 16h3a2 2 0 0 1 2 2v3"></path>
                  <path d="M16 21v-3a2 2 0 0 1 2-2h3"></path>
                {:else}
                  <path d="M8 3H5a2 2 0 0 0-2 2v3"></path>
                  <path d="M21 8V5a2 2 0 0 0-2-2h-3"></path>
                  <path d="M3 16v3a2 2 0 0 0 2 2h3"></path>
                  <path d="M16 21h3a2 2 0 0 0 2-2v-3"></path>
                {/if}
              </svg>
            </button>
          {/if}
          <div class="player-engine-toggle" title="Playback engine (test branch)">
            <button
              class:active={playerEngine === 'mpv'}
              disabled={!mpvInfo?.available}
              title={mpvInfo?.available ? `mpv ${mpvInfo.version}` : 'mpv is not installed'}
              on:click={() => switchEngine('mpv')}
            >MPV</button>
            <button
              class:active={playerEngine === 'webkit'}
              title="WebKitGTK + hls.js + ffmpeg proxy"
              on:click={() => switchEngine('webkit')}
            >WebKit</button>
          </div>
          <button class="player-close" on:click={closePlayer} aria-label="Close player">
            <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <line x1="18" y1="6" x2="6" y2="18"></line>
              <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
          </button>
        </div>
      </div>
      {#if playbackWarning}
        <div class="player-note">{playbackWarning}</div>
      {/if}
      <div class="player-container" bind:this={playerContainerEl}>
        {#if playerEngine === 'mpv'}
          <div class="mpv-stage" bind:this={mpvStageEl}>
            <div class="mpv-screen">
              <div class="mpv-screen-badge">MPV</div>
              <div class="mpv-screen-title">{playerTitle}</div>
              <div class="mpv-screen-status">
                {#if mpvStarting}
                  <span class="spinner small"></span> Starting native MPV playback…
                {:else if mpvError}
                  Native playback failed
                {:else if mpvRuntime.eof}
                  Playback finished
                {:else if mpvRuntime.pausedForCache}
                  <span class="spinner small"></span> Buffering…
                {:else if mpvRuntime.paused}
                  Paused
                {:else if mpvRuntime.active}
                  Playing in the MPV window
                {:else}
                  MPV is idle
                {/if}
              </div>
              <div class="mpv-screen-meta">
                {#if mpvRuntime.videoCodec}
                  {mpvRuntime.videoCodec.toUpperCase()}
                  {#if mpvRuntime.videoWidth > 0} {mpvRuntime.videoWidth}×{mpvRuntime.videoHeight}{/if}
                {/if}
                {#if mpvRuntime.audioCodec}
                  · {mpvRuntime.audioCodec.toUpperCase()}
                  {#if mpvRuntime.audioChannels > 0} {mpvRuntime.audioChannels}ch{/if}
                {/if}
                {#if mpvRuntime.duration > 0} · {formatTime(mpvRuntime.duration)}{/if}
              </div>
              <div class="mpv-screen-hint">
                Video is rendered natively by MPV inside this panel — no transcode and no proxy.
                Use the controls below or MPV's own on-screen controls.
              </div>
            </div>
            <div class="mpv-controls">
              <button class="mpv-btn" on:click={mpvTogglePause} title={mpvRuntime.paused || mpvRuntime.eof ? 'Play' : 'Pause'}>
                {#if mpvRuntime.paused || mpvRuntime.eof}
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h4v14H6zM14 5h4v14h-4z"/></svg>
                {/if}
                <span class="mpv-btn-label">{mpvRuntime.paused || mpvRuntime.eof ? 'Play' : 'Pause'}</span>
              </button>
              <span class="mpv-bitrate" title="Current download bitrate">
                {bitrateText}
              </span>
              <button class="mpv-btn" on:click={mpvRestart} title="Restart from the beginning">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path d="M3 12a9 9 0 1 0 3-6.7"></path>
                  <path d="M3 4v5h5"></path>
                </svg>
                <span class="mpv-btn-label">Restart</span>
              </button>
              <span class="vod-time">{formatTime(mpvRuntime.timePos)}</span>
              {#if mpvRuntime.duration > 0}
                <input
                  class="vod-seek"
                  type="range"
                  min="0"
                  max={mpvRuntime.duration}
                  step="1"
                  value={mpvRuntime.timePos}
                  style:--seek-progress={`${mpvRuntime.duration ? (mpvRuntime.timePos / mpvRuntime.duration) * 100 : 0}%`}
                  on:change={(e) => mpvSeekTo(Number(e.currentTarget.value))}
                />
                <span class="vod-time">{formatTime(mpvRuntime.duration)}</span>
              {:else}
                <span class="mpv-live">LIVE</span>
              {/if}
              <button class="mpv-btn" on:click={mpvToggleMute} title={mpvRuntime.mute ? 'Unmute' : 'Mute'}>
                {#if mpvRuntime.mute}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
                    <line x1="23" y1="9" x2="17" y2="15"></line>
                    <line x1="17" y1="9" x2="23" y2="15"></line>
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
                    <path d="M15.54 8.46a5 5 0 0 1 0 7.07"></path>
                    <path d="M19.07 4.93a10 10 0 0 1 0 14.14"></path>
                  </svg>
                {/if}
                <span class="mpv-btn-label">{mpvRuntime.mute ? 'Unmute' : 'Mute'}</span>
              </button>
              <input
                class="mpv-volume"
                type="range"
                min="0"
                max="130"
                step="1"
                value={mpvRuntime.volume}
                title={`Volume ${Math.round(mpvRuntime.volume)}%`}
                on:input={(e) => mpvSetVolume(Number(e.currentTarget.value))}
              />
              <button class="mpv-btn" on:click={mpvToggleFullscreen} title={mpvRuntime.fullscreen ? 'Exit fullscreen' : 'Fullscreen'}>
                {#if mpvRuntime.fullscreen}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M8 3v3a2 2 0 0 1-2 2H3"></path>
                    <path d="M21 8h-3a2 2 0 0 1-2-2V3"></path>
                    <path d="M3 16h3a2 2 0 0 1 2 2v3"></path>
                    <path d="M16 21v-3a2 2 0 0 1 2-2h3"></path>
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M8 3H5a2 2 0 0 0-2 2v3"></path>
                    <path d="M21 8V5a2 2 0 0 0-2-2h-3"></path>
                    <path d="M3 16v3a2 2 0 0 0 2 2h3"></path>
                    <path d="M16 21h3a2 2 0 0 0 2-2v-3"></path>
                  </svg>
                {/if}
                <span class="mpv-btn-label">{mpvRuntime.fullscreen ? 'Window' : 'Full'}</span>
              </button>
              <button class="mpv-btn" class:active={mpvRuntime.ontop} on:click={mpvToggleOntop} title={mpvRuntime.ontop ? 'Unpin MPV window' : 'Pin MPV window on top'}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path d="M12 17v5"></path>
                  <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 1 1 0 0 0 0-2H8a1 1 0 0 0 0 2 1 1 0 0 1 1 1z"></path>
                </svg>
                <span class="mpv-btn-label">Pin</span>
              </button>
            </div>
            {#if mpvError}
              <div class="player-error">
                {mpvError}
                <button class="mpv-link" on:click={() => switchEngine('webkit')}>Try the WebKit engine</button>
              </div>
            {/if}
          </div>
        {:else}
          <video
            bind:this={videoEl}
            controls={!isVod}
            autoplay
            playsinline
            on:error={handleVideoError}
            on:timeupdate={handleTimeUpdate}
            on:canplay={handlePlaybackReady}
            on:playing={handlePlaybackReady}
            on:waiting={handlePlaybackWaiting}
            on:play={() => { isPlaying = true; hidePlayerCursorWhilePlaying(); }}
            on:pause={() => { isPlaying = false; forceShowPlayerCursor(); }}
            on:ended={() => { isPlaying = false; forceShowPlayerCursor(); }}
          >
            Your browser does not support the video tag.
          </video>
          {#if isVod && !playerError}
            <div class="vod-controls">
              <button class="vod-play-btn" on:click={togglePlay} title={isPlaying ? 'Pause' : 'Play'}>
                {#if isPlaying}
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h4v14H6zM14 5h4v14h-4z"/></svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                {/if}
              </button>
              <span class="vod-time">{formatTime(displayTime)}</span>
              <input
                class="vod-seek"
                type="range"
                min="0"
                max={mediaDuration || 1}
                step="1"
                value={displayTime}
                style:--seek-progress={`${mediaDuration ? (displayTime / mediaDuration) * 100 : 0}%`}
                on:change={(e) => seekTo(Number(e.currentTarget.value))}
              />
              <span class="vod-time">{formatTime(mediaDuration)}</span>
            </div>
          {/if}
          {#if playerStatus && !playerError}
            <div class="player-status">
              <span class="spinner"></span>
              {playerStatus}
            </div>
          {/if}
          {#if playerError}
            <div class="player-error">{playerError}</div>
          {/if}
        {/if}
      </div>
    </div>
  </div>
{/if}