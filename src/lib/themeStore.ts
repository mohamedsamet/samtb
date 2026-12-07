// Theme Store - Svelte store with Tauri persistence

import { writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { themes, type ThemeId, type Theme, applyTheme, getTheme, loadSavedTheme, themeOrder } from './themes';

interface ThemeState {
  currentTheme: Theme;
  themeId: ThemeId;
  loading: boolean;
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
        await invoke('save_theme', { theme_id: themeId });
      } catch (error) {
        console.warn('Failed to save theme to Tauri store:', error);
      }
    },

    // Get all available themes
    getThemes() {
      return themeOrder.map(id => ({
        id,
        name: themes[id].name,
        description: themes[id].description,
        preview: themes[id].preview,
      }));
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