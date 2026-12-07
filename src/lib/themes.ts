// Theme System - Complete presets with colors and layout variants

export type ThemeId =
  | 'default-dark'
  | 'light'
  | 'sky'
  | 'mint'
  | 'blush'
  | 'sand'
  | 'lavender'
  | 'paper'
  | 'amoled'
  | 'high-contrast'
  | 'glassmorphism'
  | 'ocean'
  | 'sunset'
  | 'forest'
  | 'midnight'
  | 'rose'
  | 'compact';

export type LayoutVariant = 'default' | 'compact' | 'comfortable';

export interface ThemeColors {
  bgPrimary: string;
  bgSecondary: string;
  bgTertiary: string;
  accent: string;
  accentHover: string;
  accentRgb: string;
  textPrimary: string;
  textSecondary: string;
  border: string;
  // Semantic colors
  success: string;
  warning: string;
  error: string;
  info: string;
  // Sidebar
  sidebarBg: string;
  sidebarBorder: string;
  // Card
  cardBg: string;
  cardBorder: string;
  cardHoverBg: string;
  cardHoverBorder: string;
  // Input
  inputBg: string;
  inputBorder: string;
  inputFocusBorder: string;
  // Scrollbar
  scrollbarTrack: string;
  scrollbarThumb: string;
  scrollbarThumbHover: string;
  // Player
  playerBg: string;
  playerOverlay: string;
  // Gradient accents
  gradientStart: string;
  gradientEnd: string;
}

export interface ThemeLayout {
  variant: LayoutVariant;
  sidebarWidth: string;
  headerHeight: string;
  borderRadius: string;
  cardGap: string;
  cardPadding: string;
  navItemPadding: string;
  navItemGap: string;
  fontSizeBase: string;
  fontSizeSm: string;
  fontSizeXs: string;
  spacing: string;
  // Compact-specific
  density: 'default' | 'compact' | 'comfortable';
}

export interface Theme {
  id: ThemeId;
  name: string;
  description: string;
  colors: ThemeColors;
  layout: ThemeLayout;
  preview: string; // For theme selector preview
}

// Base layouts
const defaultLayout: ThemeLayout = {
  variant: 'default',
  sidebarWidth: '280px',
  headerHeight: '60px',
  borderRadius: '12px',
  cardGap: '20px',
  cardPadding: '20px',
  navItemPadding: '12px 16px',
  navItemGap: '14px',
  fontSizeBase: '0.95rem',
  fontSizeSm: '0.85rem',
  fontSizeXs: '0.75rem',
  spacing: '16px',
  density: 'default',
};

const compactLayout: ThemeLayout = {
  ...defaultLayout,
  variant: 'compact',
  sidebarWidth: '240px',
  headerHeight: '52px',
  borderRadius: '8px',
  cardGap: '12px',
  cardPadding: '14px',
  navItemPadding: '8px 12px',
  navItemGap: '10px',
  fontSizeBase: '0.88rem',
  fontSizeSm: '0.78rem',
  fontSizeXs: '0.7rem',
  spacing: '12px',
  density: 'compact',
};

// Theme definitions
export const themes: Record<ThemeId, Theme> = {
  'default-dark': {
    id: 'default-dark',
    name: 'Default Dark',
    description: 'Original purple/pink dark theme',
    colors: {
      bgPrimary: '#1a1a2e',
      bgSecondary: '#16213e',
      bgTertiary: '#0f3460',
      accent: '#e94560',
      accentHover: '#ff6b6b',
      accentRgb: '233, 69, 96',
      textPrimary: '#eaeaea',
      textSecondary: '#a0a0a0',
      border: '#2a2a4a',
      success: '#4ade80',
      warning: '#fbbf24',
      error: '#f87171',
      info: '#60a5fa',
      sidebarBg: '#16213e',
      sidebarBorder: '#2a2a4a',
      cardBg: '#16213e',
      cardBorder: '#2a2a4a',
      cardHoverBg: 'rgba(233, 69, 96, 0.06)',
      cardHoverBorder: '#e94560',
      inputBg: '#1a1a2e',
      inputBorder: '#2a2a4a',
      inputFocusBorder: '#e94560',
      scrollbarTrack: '#1a1a2e',
      scrollbarThumb: '#2a2a4a',
      scrollbarThumbHover: '#e94560',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#e94560',
      gradientEnd: '#ff6b6b',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #1a1a2e 0%, #16213e 50%, #0f3460 100%)',
  },

  // ---------------------------------------------------------------------------
  // Light family
  // ---------------------------------------------------------------------------

  light: {
    id: 'light',
    name: 'Light',
    description: 'Clean white theme with the original pink accent',
    colors: {
      bgPrimary: '#f8fafc',
      bgSecondary: '#ffffff',
      bgTertiary: '#f1f5f9',
      accent: '#e94560',
      accentHover: '#dc2626',
      accentRgb: '233, 69, 96',
      textPrimary: '#1e293b',
      textSecondary: '#64748b',
      border: '#e2e8f0',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#ffffff',
      sidebarBorder: '#e2e8f0',
      cardBg: '#ffffff',
      cardBorder: '#e2e8f0',
      cardHoverBg: 'rgba(233, 69, 96, 0.08)',
      cardHoverBorder: '#e94560',
      inputBg: '#ffffff',
      inputBorder: '#e2e8f0',
      inputFocusBorder: '#e94560',
      scrollbarTrack: '#f1f5f9',
      scrollbarThumb: '#cbd5e1',
      scrollbarThumbHover: '#e94560',
      playerBg: '#1e293b',
      playerOverlay: 'rgba(30, 41, 59, 0.95)',
      gradientStart: '#e94560',
      gradientEnd: '#dc2626',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #f8fafc 0%, #ffffff 50%, #f1f5f9 100%)',
  },

  sky: {
    id: 'sky',
    name: 'Sky',
    description: 'Cool blue daylight theme',
    colors: {
      bgPrimary: '#eef6ff',
      bgSecondary: '#ffffff',
      bgTertiary: '#dbeafe',
      accent: '#0ea5e9',
      accentHover: '#0284c7',
      accentRgb: '14, 165, 233',
      textPrimary: '#0f172a',
      textSecondary: '#475569',
      border: '#dbeafe',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#ffffff',
      sidebarBorder: '#dbeafe',
      cardBg: '#ffffff',
      cardBorder: '#dbeafe',
      cardHoverBg: 'rgba(14, 165, 233, 0.08)',
      cardHoverBorder: '#0ea5e9',
      inputBg: '#ffffff',
      inputBorder: '#bfdbfe',
      inputFocusBorder: '#0ea5e9',
      scrollbarTrack: '#eef6ff',
      scrollbarThumb: '#bfdbfe',
      scrollbarThumbHover: '#0ea5e9',
      playerBg: '#0f172a',
      playerOverlay: 'rgba(15, 23, 42, 0.95)',
      gradientStart: '#0ea5e9',
      gradientEnd: '#38bdf8',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #eef6ff 0%, #ffffff 50%, #dbeafe 100%)',
  },

  mint: {
    id: 'mint',
    name: 'Mint',
    description: 'Fresh green daytime theme',
    colors: {
      bgPrimary: '#f0fdf4',
      bgSecondary: '#ffffff',
      bgTertiary: '#dcfce7',
      accent: '#10b981',
      accentHover: '#059669',
      accentRgb: '16, 185, 129',
      textPrimary: '#052e16',
      textSecondary: '#4b5563',
      border: '#d1fae5',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#ffffff',
      sidebarBorder: '#d1fae5',
      cardBg: '#ffffff',
      cardBorder: '#d1fae5',
      cardHoverBg: 'rgba(16, 185, 129, 0.08)',
      cardHoverBorder: '#10b981',
      inputBg: '#ffffff',
      inputBorder: '#bbf7d0',
      inputFocusBorder: '#10b981',
      scrollbarTrack: '#f0fdf4',
      scrollbarThumb: '#bbf7d0',
      scrollbarThumbHover: '#10b981',
      playerBg: '#052e16',
      playerOverlay: 'rgba(5, 46, 22, 0.95)',
      gradientStart: '#10b981',
      gradientEnd: '#34d399',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #f0fdf4 0%, #ffffff 50%, #dcfce7 100%)',
  },

  blush: {
    id: 'blush',
    name: 'Blush',
    description: 'Soft pink light theme',
    colors: {
      bgPrimary: '#fdf2f8',
      bgSecondary: '#ffffff',
      bgTertiary: '#fce7f3',
      accent: '#ec4899',
      accentHover: '#db2777',
      accentRgb: '236, 72, 153',
      textPrimary: '#500724',
      textSecondary: '#6b7280',
      border: '#fbcfe8',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#ffffff',
      sidebarBorder: '#fbcfe8',
      cardBg: '#ffffff',
      cardBorder: '#fbcfe8',
      cardHoverBg: 'rgba(236, 72, 153, 0.08)',
      cardHoverBorder: '#ec4899',
      inputBg: '#ffffff',
      inputBorder: '#fbcfe8',
      inputFocusBorder: '#ec4899',
      scrollbarTrack: '#fdf2f8',
      scrollbarThumb: '#fbcfe8',
      scrollbarThumbHover: '#ec4899',
      playerBg: '#500724',
      playerOverlay: 'rgba(80, 7, 36, 0.95)',
      gradientStart: '#ec4899',
      gradientEnd: '#f472b6',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #fdf2f8 0%, #ffffff 50%, #fce7f3 100%)',
  },

  sand: {
    id: 'sand',
    name: 'Sand',
    description: 'Warm cream theme with amber accent',
    colors: {
      bgPrimary: '#fdf8f0',
      bgSecondary: '#fffdf9',
      bgTertiary: '#f5e9d7',
      accent: '#d97706',
      accentHover: '#b45309',
      accentRgb: '217, 119, 6',
      textPrimary: '#3b2f1e',
      textSecondary: '#7c6a52',
      border: '#ead7bd',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#fffdf9',
      sidebarBorder: '#ead7bd',
      cardBg: '#fffdf9',
      cardBorder: '#ead7bd',
      cardHoverBg: 'rgba(217, 119, 6, 0.08)',
      cardHoverBorder: '#d97706',
      inputBg: '#fffdf9',
      inputBorder: '#e0c9a6',
      inputFocusBorder: '#d97706',
      scrollbarTrack: '#fdf8f0',
      scrollbarThumb: '#e0c9a6',
      scrollbarThumbHover: '#d97706',
      playerBg: '#2b2116',
      playerOverlay: 'rgba(43, 33, 22, 0.95)',
      gradientStart: '#d97706',
      gradientEnd: '#f59e0b',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #fdf8f0 0%, #fffdf9 50%, #f5e9d7 100%)',
  },

  lavender: {
    id: 'lavender',
    name: 'Lavender',
    description: 'Soft purple light theme',
    colors: {
      bgPrimary: '#f5f3ff',
      bgSecondary: '#ffffff',
      bgTertiary: '#ede9fe',
      accent: '#7c3aed',
      accentHover: '#6d28d9',
      accentRgb: '124, 58, 237',
      textPrimary: '#2e1065',
      textSecondary: '#6b7280',
      border: '#ddd6fe',
      success: '#16a34a',
      warning: '#d97706',
      error: '#dc2626',
      info: '#2563eb',
      sidebarBg: '#ffffff',
      sidebarBorder: '#ddd6fe',
      cardBg: '#ffffff',
      cardBorder: '#ddd6fe',
      cardHoverBg: 'rgba(124, 58, 237, 0.08)',
      cardHoverBorder: '#7c3aed',
      inputBg: '#ffffff',
      inputBorder: '#ddd6fe',
      inputFocusBorder: '#7c3aed',
      scrollbarTrack: '#f5f3ff',
      scrollbarThumb: '#ddd6fe',
      scrollbarThumbHover: '#7c3aed',
      playerBg: '#2e1065',
      playerOverlay: 'rgba(46, 16, 101, 0.95)',
      gradientStart: '#7c3aed',
      gradientEnd: '#a78bfa',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #f5f3ff 0%, #ffffff 50%, #ede9fe 100%)',
  },

  paper: {
    id: 'paper',
    name: 'Paper',
    description: 'Warm sepia reading theme',
    colors: {
      bgPrimary: '#fdf6e3',
      bgSecondary: '#fffbeb',
      bgTertiary: '#eee8d5',
      accent: '#2aa198',
      accentHover: '#238b82',
      accentRgb: '42, 161, 152',
      textPrimary: '#073642',
      textSecondary: '#657b83',
      border: '#e4dcc3',
      success: '#859900',
      warning: '#b58900',
      error: '#dc322f',
      info: '#268bd2',
      sidebarBg: '#fffbeb',
      sidebarBorder: '#e4dcc3',
      cardBg: '#fffbeb',
      cardBorder: '#e4dcc3',
      cardHoverBg: 'rgba(42, 161, 152, 0.08)',
      cardHoverBorder: '#2aa198',
      inputBg: '#fffbeb',
      inputBorder: '#e4dcc3',
      inputFocusBorder: '#2aa198',
      scrollbarTrack: '#fdf6e3',
      scrollbarThumb: '#e4dcc3',
      scrollbarThumbHover: '#2aa198',
      playerBg: '#002b36',
      playerOverlay: 'rgba(0, 43, 54, 0.95)',
      gradientStart: '#2aa198',
      gradientEnd: '#268bd2',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #fdf6e3 0%, #fffbeb 50%, #eee8d5 100%)',
  },

  // ---------------------------------------------------------------------------
  // Dark family
  // ---------------------------------------------------------------------------

  amoled: {
    id: 'amoled',
    name: 'AMOLED',
    description: 'True black with cyan accent, saves battery',
    colors: {
      bgPrimary: '#000000',
      bgSecondary: '#0a0a0a',
      bgTertiary: '#121212',
      accent: '#22d3ee',
      accentHover: '#67e8f9',
      accentRgb: '34, 211, 238',
      textPrimary: '#ffffff',
      textSecondary: '#a0a0a0',
      border: '#1f1f1f',
      success: '#4ade80',
      warning: '#fbbf24',
      error: '#f87171',
      info: '#60a5fa',
      sidebarBg: '#0a0a0a',
      sidebarBorder: '#1f1f1f',
      cardBg: '#0a0a0a',
      cardBorder: '#1f1f1f',
      cardHoverBg: 'rgba(34, 211, 238, 0.1)',
      cardHoverBorder: '#22d3ee',
      inputBg: '#000000',
      inputBorder: '#1f1f1f',
      inputFocusBorder: '#22d3ee',
      scrollbarTrack: '#000000',
      scrollbarThumb: '#1f1f1f',
      scrollbarThumbHover: '#22d3ee',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 1)',
      gradientStart: '#22d3ee',
      gradientEnd: '#67e8f9',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #000000 0%, #0a0a0a 50%, #121212 100%)',
  },

  'high-contrast': {
    id: 'high-contrast',
    name: 'High Contrast',
    description: 'Maximum contrast for accessibility',
    colors: {
      bgPrimary: '#000000',
      bgSecondary: '#000000',
      bgTertiary: '#1a1a1a',
      accent: '#ffff00',
      accentHover: '#ffff66',
      accentRgb: '255, 255, 0',
      textPrimary: '#ffffff',
      textSecondary: '#cccccc',
      border: '#ffffff',
      success: '#00ff00',
      warning: '#ffff00',
      error: '#ff0000',
      info: '#00ffff',
      sidebarBg: '#000000',
      sidebarBorder: '#ffffff',
      cardBg: '#000000',
      cardBorder: '#ffffff',
      cardHoverBg: '#333333',
      cardHoverBorder: '#ffff00',
      inputBg: '#000000',
      inputBorder: '#ffffff',
      inputFocusBorder: '#ffff00',
      scrollbarTrack: '#000000',
      scrollbarThumb: '#ffffff',
      scrollbarThumbHover: '#ffff00',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 1)',
      gradientStart: '#ffff00',
      gradientEnd: '#ffff66',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #000000 0%, #000000 50%, #1a1a1a 100%)',
  },

  glassmorphism: {
    id: 'glassmorphism',
    name: 'Glassmorphism',
    description: 'Frosted glass effect with violet accent',
    colors: {
      bgPrimary: '#0f172a',
      bgSecondary: 'rgba(30, 41, 59, 0.7)',
      bgTertiary: 'rgba(51, 65, 85, 0.5)',
      accent: '#818cf8',
      accentHover: '#a5b4fc',
      accentRgb: '129, 140, 248',
      textPrimary: '#f1f5f9',
      textSecondary: '#94a3b8',
      border: 'rgba(148, 163, 184, 0.2)',
      success: '#4ade80',
      warning: '#fbbf24',
      error: '#f87171',
      info: '#60a5fa',
      sidebarBg: 'rgba(15, 23, 42, 0.8)',
      sidebarBorder: 'rgba(148, 163, 184, 0.15)',
      cardBg: 'rgba(30, 41, 59, 0.6)',
      cardBorder: 'rgba(148, 163, 184, 0.15)',
      cardHoverBg: 'rgba(129, 140, 248, 0.12)',
      cardHoverBorder: 'rgba(129, 140, 248, 0.5)',
      inputBg: 'rgba(15, 23, 42, 0.8)',
      inputBorder: 'rgba(148, 163, 184, 0.2)',
      inputFocusBorder: 'rgba(129, 140, 248, 0.5)',
      scrollbarTrack: 'transparent',
      scrollbarThumb: 'rgba(148, 163, 184, 0.3)',
      scrollbarThumbHover: 'rgba(129, 140, 248, 0.6)',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.85)',
      gradientStart: '#818cf8',
      gradientEnd: '#a5b4fc',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #0f172a 0%, #1e293b 50%, #334155 100%)',
  },

  ocean: {
    id: 'ocean',
    name: 'Ocean',
    description: 'Deep blue ocean tones',
    colors: {
      bgPrimary: '#0c1d2e',
      bgSecondary: '#112d4a',
      bgTertiary: '#1a3a5c',
      accent: '#00b4d8',
      accentHover: '#48cae4',
      accentRgb: '0, 180, 216',
      textPrimary: '#e0f2f1',
      textSecondary: '#80deea',
      border: '#1e5a7a',
      success: '#26a69a',
      warning: '#ffca28',
      error: '#ef5350',
      info: '#29b6f6',
      sidebarBg: '#112d4a',
      sidebarBorder: '#1e5a7a',
      cardBg: '#112d4a',
      cardBorder: '#1e5a7a',
      cardHoverBg: 'rgba(0, 180, 216, 0.1)',
      cardHoverBorder: '#00b4d8',
      inputBg: '#0c1d2e',
      inputBorder: '#1e5a7a',
      inputFocusBorder: '#00b4d8',
      scrollbarTrack: '#0c1d2e',
      scrollbarThumb: '#1e5a7a',
      scrollbarThumbHover: '#00b4d8',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#00b4d8',
      gradientEnd: '#48cae4',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #0c1d2e 0%, #112d4a 50%, #1a3a5c 100%)',
  },

  sunset: {
    id: 'sunset',
    name: 'Sunset',
    description: 'Warm maroon and orange sunset tones',
    colors: {
      bgPrimary: '#2d142c',
      bgSecondary: '#4a1a3a',
      bgTertiary: '#6b2d4a',
      accent: '#ff6b35',
      accentHover: '#ff9a5a',
      accentRgb: '255, 107, 53',
      textPrimary: '#ffe8e1',
      textSecondary: '#ffccbc',
      border: '#8b3a4a',
      success: '#81c784',
      warning: '#ffb74d',
      error: '#e57373',
      info: '#ff8a65',
      sidebarBg: '#4a1a3a',
      sidebarBorder: '#8b3a4a',
      cardBg: '#4a1a3a',
      cardBorder: '#8b3a4a',
      cardHoverBg: 'rgba(255, 107, 53, 0.1)',
      cardHoverBorder: '#ff6b35',
      inputBg: '#2d142c',
      inputBorder: '#8b3a4a',
      inputFocusBorder: '#ff6b35',
      scrollbarTrack: '#2d142c',
      scrollbarThumb: '#8b3a4a',
      scrollbarThumbHover: '#ff6b35',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#ff6b35',
      gradientEnd: '#ff9a5a',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #2d142c 0%, #4a1a3a 50%, #6b2d4a 100%)',
  },

  forest: {
    id: 'forest',
    name: 'Forest',
    description: 'Deep green forest tones',
    colors: {
      bgPrimary: '#0d1f12',
      bgSecondary: '#143d21',
      bgTertiary: '#1b5e2f',
      accent: '#2ecc71',
      accentHover: '#58d68d',
      accentRgb: '46, 204, 113',
      textPrimary: '#e8f5e9',
      textSecondary: '#a5d6a7',
      border: '#2e7d32',
      success: '#4caf50',
      warning: '#ffb74d',
      error: '#e57373',
      info: '#29b6f6',
      sidebarBg: '#143d21',
      sidebarBorder: '#2e7d32',
      cardBg: '#143d21',
      cardBorder: '#2e7d32',
      cardHoverBg: 'rgba(46, 204, 113, 0.1)',
      cardHoverBorder: '#2ecc71',
      inputBg: '#0d1f12',
      inputBorder: '#2e7d32',
      inputFocusBorder: '#2ecc71',
      scrollbarTrack: '#0d1f12',
      scrollbarThumb: '#2e7d32',
      scrollbarThumbHover: '#2ecc71',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#2ecc71',
      gradientEnd: '#58d68d',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #0d1f12 0%, #143d21 50%, #1b5e2f 100%)',
  },

  midnight: {
    id: 'midnight',
    name: 'Midnight',
    description: 'Deep blue-purple midnight tones',
    colors: {
      bgPrimary: '#0a0e27',
      bgSecondary: '#12183d',
      bgTertiary: '#1a237e',
      accent: '#6c5ce7',
      accentHover: '#8a7df0',
      accentRgb: '108, 92, 231',
      textPrimary: '#e8eaf6',
      textSecondary: '#c5cae9',
      border: '#283593',
      success: '#26a69a',
      warning: '#ffca28',
      error: '#ef5350',
      info: '#5c6bc0',
      sidebarBg: '#12183d',
      sidebarBorder: '#283593',
      cardBg: '#12183d',
      cardBorder: '#283593',
      cardHoverBg: 'rgba(108, 92, 231, 0.1)',
      cardHoverBorder: '#6c5ce7',
      inputBg: '#0a0e27',
      inputBorder: '#283593',
      inputFocusBorder: '#6c5ce7',
      scrollbarTrack: '#0a0e27',
      scrollbarThumb: '#283593',
      scrollbarThumbHover: '#6c5ce7',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#6c5ce7',
      gradientEnd: '#8a7df0',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #0a0e27 0%, #12183d 50%, #1a237e 100%)',
  },

  rose: {
    id: 'rose',
    name: 'Rose',
    description: 'Deep plum theme with rose accent',
    colors: {
      bgPrimary: '#1a0b1e',
      bgSecondary: '#2a1230',
      bgTertiary: '#3d1a45',
      accent: '#f472b6',
      accentHover: '#f9a8d4',
      accentRgb: '244, 114, 182',
      textPrimary: '#fce7f3',
      textSecondary: '#e9a8d5',
      border: '#5a2a5e',
      success: '#81c784',
      warning: '#ffb74d',
      error: '#e57373',
      info: '#f472b6',
      sidebarBg: '#2a1230',
      sidebarBorder: '#5a2a5e',
      cardBg: '#2a1230',
      cardBorder: '#5a2a5e',
      cardHoverBg: 'rgba(244, 114, 182, 0.1)',
      cardHoverBorder: '#f472b6',
      inputBg: '#1a0b1e',
      inputBorder: '#5a2a5e',
      inputFocusBorder: '#f472b6',
      scrollbarTrack: '#1a0b1e',
      scrollbarThumb: '#5a2a5e',
      scrollbarThumbHover: '#f472b6',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#f472b6',
      gradientEnd: '#f9a8d4',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #1a0b1e 0%, #2a1230 50%, #3d1a45 100%)',
  },

  compact: {
    id: 'compact',
    name: 'Compact Graphite',
    description: 'High density graphite layout with emerald accent',
    colors: {
      bgPrimary: '#16181d',
      bgSecondary: '#1e2128',
      bgTertiary: '#272b34',
      accent: '#34d399',
      accentHover: '#6ee7b7',
      accentRgb: '52, 211, 153',
      textPrimary: '#e5e7eb',
      textSecondary: '#9ca3af',
      border: '#2f3440',
      success: '#4ade80',
      warning: '#fbbf24',
      error: '#f87171',
      info: '#60a5fa',
      sidebarBg: '#1e2128',
      sidebarBorder: '#2f3440',
      cardBg: '#1e2128',
      cardBorder: '#2f3440',
      cardHoverBg: 'rgba(52, 211, 153, 0.08)',
      cardHoverBorder: '#34d399',
      inputBg: '#16181d',
      inputBorder: '#2f3440',
      inputFocusBorder: '#34d399',
      scrollbarTrack: '#16181d',
      scrollbarThumb: '#2f3440',
      scrollbarThumbHover: '#34d399',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#34d399',
      gradientEnd: '#6ee7b7',
    },
    layout: compactLayout,
    preview: 'linear-gradient(135deg, #16181d 0%, #1e2128 50%, #272b34 100%)',
  },
};

export const themeOrder: ThemeId[] = [
  'default-dark',
  'light',
  'sky',
  'mint',
  'blush',
  'sand',
  'lavender',
  'paper',
  'amoled',
  'high-contrast',
  'glassmorphism',
  'ocean',
  'sunset',
  'forest',
  'midnight',
  'rose',
  'compact',
];

export function getTheme(id: ThemeId): Theme {
  return themes[id] || themes['default-dark'];
}

export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  const { colors, layout } = theme;

  // Apply colors
  Object.entries(colors).forEach(([key, value]) => {
    const cssVar = `--${key.replace(/([A-Z])/g, '-$1').toLowerCase()}`;
    root.style.setProperty(cssVar, value);
  });

  // Apply layout
  Object.entries(layout).forEach(([key, value]) => {
    if (key !== 'variant' && key !== 'density') {
      const cssVar = `--${key.replace(/([A-Z])/g, '-$1').toLowerCase()}`;
      root.style.setProperty(cssVar, value);
    }
  });

  // Set theme attribute for conditional CSS
  document.documentElement.setAttribute('data-theme', theme.id);
  document.documentElement.setAttribute('data-theme-layout', layout.variant);
  document.documentElement.setAttribute('data-theme-density', layout.density);

  // Store in localStorage
  localStorage.setItem('theme', theme.id);
}

export function loadSavedTheme(): ThemeId {
  const saved = localStorage.getItem('theme') as ThemeId | null;
  if (saved && themes[saved]) return saved;
  return 'default-dark';
}