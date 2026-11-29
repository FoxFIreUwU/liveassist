/* Self-contained splash lifecycle. No network calls, polling, or progress UI. */
(() => {
  const splash = document.getElementById('splash');
  if (!splash) return;
  const dismiss = () => {
    splash.classList.add('is-leaving');
    window.setTimeout(() => splash.remove(), 760);
  };
  if (window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    window.setTimeout(dismiss, 650);
  } else {
    window.setTimeout(dismiss, 2850);
  }
})();
