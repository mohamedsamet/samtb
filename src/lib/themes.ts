// Theme System - Complete presets with colors and layout variants

export type ThemeId =
  | 'default-dark'
  | 'light'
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
      playerBg: '#000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#e94560',
      gradientEnd: '#ff6b6b',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #1a1a2e 0%, #16213e 50%, #0f3460 100%)',
  },

  light: {
    id: 'light',
    name: 'Light',
    description: 'Clean light theme for daytime use',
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
      success: '#22c55e',
      warning: '#f59e0b',
      error: '#ef4444',
      info: '#3b82f6',
      sidebarBg: '#ffffff',
      sidebarBorder: '#e2e8f0',
      cardBg: '#ffffff',
      cardBorder: '#e2e8f0',
      cardHoverBg: 'rgba(233, 69, 96, 0.08)',
      cardHoverBorder: '#e94560',
      inputBg: '#f8fafc',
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

  amoled: {
    id: 'amoled',
    name: 'AMOLED',
    description: 'True black for OLED screens, saves battery',
    colors: {
      bgPrimary: '#000000',
      bgSecondary: '#0a0a0a',
      bgTertiary: '#121212',
      accent: '#e94560',
      accentHover: '#ff6b6b',
      accentRgb: '233, 69, 96',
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
      cardHoverBg: 'rgba(233, 69, 96, 0.1)',
      cardHoverBorder: '#e94560',
      inputBg: '#000000',
      inputBorder: '#1f1f1f',
      inputFocusBorder: '#e94560',
      scrollbarTrack: '#000000',
      scrollbarThumb: '#1f1f1f',
      scrollbarThumbHover: '#e94560',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 1)',
      gradientStart: '#e94560',
      gradientEnd: '#ff6b6b',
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
    description: 'Frosted glass effect with blur',
    colors: {
      bgPrimary: '#0f172a',
      bgSecondary: 'rgba(30, 41, 59, 0.7)',
      bgTertiary: 'rgba(51, 65, 85, 0.5)',
      accent: '#e94560',
      accentHover: '#ff6b6b',
      accentRgb: '233, 69, 96',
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
      cardHoverBg: 'rgba(233, 69, 96, 0.12)',
      cardHoverBorder: 'rgba(233, 69, 96, 0.5)',
      inputBg: 'rgba(15, 23, 42, 0.8)',
      inputBorder: 'rgba(148, 163, 184, 0.2)',
      inputFocusBorder: 'rgba(233, 69, 96, 0.5)',
      scrollbarTrack: 'transparent',
      scrollbarThumb: 'rgba(148, 163, 184, 0.3)',
      scrollbarThumbHover: 'rgba(233, 69, 96, 0.6)',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.85)',
      gradientStart: '#e94560',
      gradientEnd: '#ff6b6b',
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
    description: 'Warm orange/red sunset tones',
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
    description: 'Soft pink/rose gold tones',
    colors: {
      bgPrimary: '#2d142c',
      bgSecondary: '#4a1a3a',
      bgTertiary: '#6b2d4a',
      accent: '#f43f5e',
      accentHover: '#fb7185',
      accentRgb: '244, 63, 94',
      textPrimary: '#ffe8e8',
      textSecondary: '#fda4af',
      border: '#8b2a4a',
      success: '#81c784',
      warning: '#ffb74d',
      error: '#e57373',
      info: '#f472b6',
      sidebarBg: '#4a1a3a',
      sidebarBorder: '#8b2a4a',
      cardBg: '#4a1a3a',
      cardBorder: '#8b2a4a',
      cardHoverBg: 'rgba(244, 63, 94, 0.1)',
      cardHoverBorder: '#f43f5e',
      inputBg: '#2d142c',
      inputBorder: '#8b2a4a',
      inputFocusBorder: '#f43f5e',
      scrollbarTrack: '#2d142c',
      scrollbarThumb: '#8b2a4a',
      scrollbarThumbHover: '#f43f5e',
      playerBg: '#000000',
      playerOverlay: 'rgba(0, 0, 0, 0.9)',
      gradientStart: '#f43f5e',
      gradientEnd: '#fb7185',
    },
    layout: defaultLayout,
    preview: 'linear-gradient(135deg, #2d142c 0%, #4a1a3a 50%, #6b2d4a 100%)',
  },

  compact: {
    id: 'compact',
    name: 'Compact',
    description: 'High density layout for more content',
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
    layout: compactLayout,
    preview: 'linear-gradient(135deg, #1a1a2e 0%, #16213e 50%, #0f3460 100%)',
  },
};

export const themeOrder: ThemeId[] = [
  'default-dark',
  'light',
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