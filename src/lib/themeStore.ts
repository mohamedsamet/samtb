// Theme Store - Svelte store with Tauri persistence

import { writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { themes, type ThemeId, type Theme, applyTheme, getTheme, loadSavedTheme, themeOrder } from './themes';

interface ThemeState {
  currentTheme: Theme;
  themeId: ThemeId;
  loading: boolean;
}

// Pick a readable foreground for text/icon drawn on the accent color.
function onAccent(hex: string): '#111111' | '#ffffff' {
  const value = hex.replace('#', '');
  const r = parseInt(value.slice(0, 2), 16);
  const g = parseInt(value.slice(2, 4), 16);
  const b = parseInt(value.slice(4, 6), 16);
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return luminance > 0.6 ? '#111111' : '#ffffff';
}

function createThemeStore() {
  const { subscribe, set, update } = writable<ThemeState>({
    currentTheme: getTheme('default-dark'),
    themeId: 'default-dark',
    loading: true,
  });

  return {
    subscribe,
    
    // Initialize theme from Tauri store or localStorage fallback
    async init() {
      try {
        const savedTheme = await invoke<string | null>('load_theme');
        const themeId = (savedTheme && themes[savedTheme as ThemeId]) ? savedTheme as ThemeId : loadSavedTheme();
        const theme = getTheme(themeId);
        applyTheme(theme);
        set({ currentTheme: theme, themeId, loading: false });
      } catch (error) {
        // Fallback to localStorage if Tauri store fails
        const themeId = loadSavedTheme();
        const theme = getTheme(themeId);
        applyTheme(theme);
        set({ currentTheme: theme, themeId, loading: false });
      }
    },

    // Set theme and persist to Tauri store
    async setTheme(themeId: ThemeId) {
      const theme = getTheme(themeId);
      applyTheme(theme);
      update(state => ({ ...state, currentTheme: theme, themeId }));
      
      try {
        await invoke('save_theme', { themeId });
      } catch (error) {
        console.warn('Failed to save theme to Tauri store:', error);
      }
    },

    // Get all available themes with the colors needed to render each card
    // using that theme's own palette.
    getThemes() {
      return themeOrder.map(id => {
        const { colors } = themes[id];
        return {
          id,
          name: themes[id].name,
          description: themes[id].description,
          preview: themes[id].preview,
          accent: colors.accent,
          accentHover: colors.accentHover,
          accentRgb: colors.accentRgb,
          bgPrimary: colors.bgPrimary,
          bgSecondary: colors.bgSecondary,
          textPrimary: colors.textPrimary,
          textSecondary: colors.textSecondary,
          border: colors.border,
          onAccent: onAccent(colors.accent),
        };
      });
    },

    // Get theme by ID
    getTheme(themeId: ThemeId): Theme {
      return getTheme(themeId);
    },

    // Check if theme is current
    isCurrent(themeId: ThemeId) {
      let current = false;
      update(state => {
        current = state.themeId === themeId;
        return state;
      });
      return current;
    },
  };
}

export const themeStore = createThemeStore();