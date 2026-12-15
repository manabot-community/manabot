(function () {
  const STORAGE_KEY = 'manabot.theme';
  const root = document.documentElement;
  const themeButtons = [...document.querySelectorAll('[data-theme-pick]')];

  function readSavedTheme() {
    try {
      const saved = localStorage.getItem(STORAGE_KEY);
      return saved === 'light' || saved === 'dark' ? saved : null;
    } catch {
      return null;
    }
  }

  function saveTheme(theme) {
    try {
      localStorage.setItem(STORAGE_KEY, theme);
    } catch {
      /* storage unavailable */
    }
  }

  function syncThemeControls() {
    const current = root.dataset.theme === 'dark' ? 'dark' : 'light';
    for (const btn of themeButtons) {
      btn.setAttribute('aria-pressed', String(btn.dataset.themePick === current));
    }
  }

  syncThemeControls();

  for (const btn of themeButtons) {
    btn.addEventListener('click', () => {
      const next = btn.dataset.themePick === 'dark' ? 'dark' : 'light';
      root.dataset.theme = next;
      saveTheme(next);
      syncThemeControls();
    });
  }

  if (window.matchMedia) {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    mq.addEventListener('change', (e) => {
      if (readSavedTheme() === null) {
        root.dataset.theme = e.matches ? 'dark' : 'light';
        syncThemeControls();
      }
    });
  }

  // Academy self-play hero video controls + reduced-motion respect + expand dialog.
  const heroVideo = document.getElementById('academy-video');
  const toggleBtn = document.getElementById('video-toggle');
  const expandBtn = document.getElementById('video-expand');
  const modal = document.getElementById('video-modal');
  const modalVideo = document.getElementById('modal-video');
  const modalClose = document.getElementById('modal-close');

  if (heroVideo && toggleBtn) {
    const reduced = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (reduced) {
      heroVideo.pause();
    }

    function syncPlayLabel() {
      toggleBtn.textContent = heroVideo.paused ? 'Play' : 'Pause';
      toggleBtn.setAttribute('aria-pressed', String(!heroVideo.paused));
    }

    heroVideo.addEventListener('play', syncPlayLabel);
    heroVideo.addEventListener('pause', syncPlayLabel);
    syncPlayLabel();

    toggleBtn.addEventListener('click', () => {
      if (heroVideo.paused) {
        heroVideo.play().catch(() => {});
      } else {
        heroVideo.pause();
      }
    });
  }

  if (expandBtn && modal && modalVideo) {
    expandBtn.addEventListener('click', () => {
      if (heroVideo) {
        modalVideo.currentTime = heroVideo.currentTime;
        heroVideo.pause();
      }
      modal.showModal();
      modalVideo.play().catch(() => {});
    });

    function closeModal() {
      modalVideo.pause();
      if (heroVideo) {
        heroVideo.currentTime = modalVideo.currentTime;
      }
      modal.close();
    }

    if (modalClose) modalClose.addEventListener('click', closeModal);
    modal.addEventListener('click', (e) => {
      if (e.target === modal) closeModal();
    });
    modal.addEventListener('cancel', (e) => {
      e.preventDefault();
      closeModal();
    });
  }

  // Copy button on local install command.
  for (const btn of document.querySelectorAll('[data-copy-target]')) {
    btn.addEventListener('click', async () => {
      const target = document.getElementById(btn.dataset.copyTarget);
      if (!target || !navigator.clipboard) return;
      try {
        await navigator.clipboard.writeText(target.textContent.trim());
        btn.textContent = 'Copied';
        setTimeout(() => {
          btn.textContent = 'Copy';
        }, 1400);
      } catch {
        /* clipboard blocked */
      }
    });
  }
})();
