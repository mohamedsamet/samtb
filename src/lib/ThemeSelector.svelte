<!-- Theme Selector Component -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { themeStore } from './themeStore';
  import type { ThemeId } from './themes';

  export let onClose: () => void;

  interface ThemeCard {
    id: ThemeId;
    name: string;
    description: string;
    preview: string;
    accent: string;
    accentHover: string;
    accentRgb: string;
    bgPrimary: string;
    bgSecondary: string;
    textPrimary: string;
    textSecondary: string;
    border: string;
    onAccent: string;
  }

  let themes: ThemeCard[] = [];
  let currentThemeId: ThemeId = 'default-dark';
  let loading = true;

  onMount(() => {
    themes = themeStore.getThemes();

    // Keep the selected-card highlight in sync with the store.
    const unsubscribe = themeStore.subscribe(state => {
      currentThemeId = state.themeId;
      loading = state.loading;
    });

    return unsubscribe;
  });

  async function selectTheme(themeId: ThemeId) {
    await themeStore.setTheme(themeId);
  }

  function close() {
    onClose();
  }
</script>

<div
  class="theme-selector-overlay"
  role="presentation"
  on:click={(e) => {
    // Only a backdrop click closes; clicks inside the dialog must not.
    if (e.target === e.currentTarget) close();
  }}
>
  <div
    class="theme-selector-modal"
    role="dialog"
    aria-modal="true"
    aria-label="Choose Theme"
    tabindex="-1"
  >
    <div class="theme-selector-header">
      <h3 class="theme-selector-title">Choose Theme</h3>
      <button class="theme-selector-close" on:click={close} aria-label="Close">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <line x1="18" y1="6" x2="6" y2="18"></line>
          <line x1="6" y1="6" x2="18" y2="18"></line>
        </svg>
      </button>
    </div>
    
    {#if loading}
      <div class="theme-selector-loading">
        <div class="spinner"></div>
        <p>Loading themes...</p>
      </div>
    {:else}
      <div class="theme-selector-grid">
        {#each themes as theme}
          <button
            class="theme-card {theme.id === currentThemeId ? 'active' : ''}"
            style="--theme-accent: {theme.accent}; --theme-accent-hover: {theme.accentHover}; --theme-accent-rgb: {theme.accentRgb}; --theme-bg: {theme.bgPrimary}; --theme-border: {theme.border};"
            on:click={() => selectTheme(theme.id)}
            aria-current={theme.id === currentThemeId ? 'true' : 'false'}
            aria-label={theme.name}
          >
            <div class="theme-preview" style="background: {theme.bgPrimary}">
              <span class="theme-accent-bar" style="background: {theme.accent}"></span>
            </div>
            <div class="theme-info">
              <h4 class="theme-name">{theme.name}</h4>
              <p class="theme-description">{theme.description}</p>
            </div>
            <div class="theme-swatches" aria-hidden="true">
              <span class="swatch" style="background: {theme.bgPrimary}" title="Background"></span>
              <span class="swatch" style="background: {theme.bgSecondary}" title="Surface"></span>
              <span class="swatch" style="background: {theme.textPrimary}" title="Text"></span>
              <span class="swatch swatch-accent" style="background: {theme.accent}" title="Accent"></span>
            </div>
            {#if theme.id === currentThemeId}
              <div class="theme-check" style="background: {theme.accent}; color: {theme.onAccent}">
                <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
                  <polyline points="20 6 9 17 4 12"></polyline>
                </svg>
              </div>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .theme-selector-overlay {
    position: fixed;
    inset: 0;
    background-color: rgba(0, 0, 0, 0.7);
    z-index: 200;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    animation: fadeIn 0.2s ease;
  }

  @keyframes fadeIn {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  .theme-selector-modal {
    background-color: var(--card-bg, var(--bg-secondary));
    border: 1px solid var(--card-border, var(--border));
    border-radius: var(--border-radius, 16px);
    width: 100%;
    max-width: 720px;
    max-height: 80vh;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-shadow: 0 24px 48px rgba(0, 0, 0, 0.4);
    animation: slideUp 0.3s cubic-bezier(0.4, 0, 0.2, 1);
  }

  @keyframes slideUp {
    from { 
      opacity: 0;
      transform: translateY(20px);
    }
    to { 
      opacity: 1;
      transform: translateY(0);
    }
  }

  .theme-selector-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 20px 24px;
    border-bottom: 1px solid var(--card-border, var(--border));
  }

  .theme-selector-title {
    font-size: 1.25rem;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0;
  }

  .theme-selector-close {
    width: 36px;
    height: 36px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-radius: 50%;
    color: var(--text-secondary);
    cursor: pointer;
    transition: all 0.2s ease;
  }

  .theme-selector-close:hover {
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
  }

  .theme-selector-loading {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 48px 24px;
    gap: 16px;
    color: var(--text-secondary);
  }

  .spinner {
    width: 32px;
    height: 32px;
    border: 3px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .theme-selector-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 16px;
    padding: 20px;
    overflow-y: auto;
    max-height: calc(80vh - 100px);
  }

  .theme-card {
    position: relative;
    /* Keep the card readable in the current theme; the palette is shown
       by the colored rectangle and swatches inside it. */
    background-color: var(--card-bg, var(--bg-secondary));
    border: 2px solid var(--card-border, var(--border));
    border-radius: var(--border-radius, 12px);
    padding: 16px;
    cursor: pointer;
    transition: all 0.2s ease;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow: hidden;
    text-align: left;
  }

  .theme-card:hover {
    border-color: var(--theme-accent);
    transform: translateY(-2px);
    box-shadow: 0 8px 24px rgba(var(--theme-accent-rgb), 0.22);
  }

  .theme-card.active {
    border-color: var(--theme-accent);
    box-shadow: 0 0 0 2px var(--theme-accent), 0 8px 24px rgba(var(--theme-accent-rgb), 0.25);
  }

  .theme-preview {
    height: 80px;
    border-radius: calc(var(--border-radius, 12px) - 4px);
    position: relative;
    overflow: hidden;
    border: 1px solid var(--theme-border);
    /* Lift the rectangle off the current-theme card so it stays visible
       even when the previewed palette is similar to the active one. */
    box-shadow: 0 0 0 1px rgba(var(--theme-accent-rgb), 0.35);
  }

  /* Colored strip so each card shows the accent it would activate. */
  .theme-accent-bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 5px;
  }

  .theme-swatches {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
  }

  .swatch {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid var(--card-border, var(--border));
    flex-shrink: 0;
  }

  .swatch-accent {
    width: 18px;
    height: 18px;
    box-shadow: 0 0 0 2px var(--theme-accent);
  }

  .theme-info {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-height: 56px;
  }

  .theme-name {
    font-size: 0.95rem;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .theme-description {
    font-size: 0.8rem;
    color: var(--text-secondary);
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .theme-check {
    position: absolute;
    top: 12px;
    right: 12px;
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--theme-accent);
    border-radius: 50%;
    color: #fff;
    animation: checkPop 0.2s cubic-bezier(0.4, 0, 0.2, 1);
  }

  @keyframes checkPop {
    from { transform: scale(0); opacity: 0; }
    to { transform: scale(1); opacity: 1; }
  }

  /* Responsive */
  @media (max-width: 640px) {
    .theme-selector-grid {
      grid-template-columns: 1fr;
    }
    
    .theme-selector-modal {
      max-height: 90vh;
    }
  }
</style>