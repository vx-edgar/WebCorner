// Comms "glass": the messenger pages turn see-through over the window's Mica, Acrylic or glass,
// while message bubbles, menus and popups keep their own solid colors. It changes each app's own
// color variables rather than its layout, so most redesigns leave it working.
// shortcut: variable names are each app's own; when an app turns solid again after an update,
// add its new background variables to its line below.
(() => {
  if (window.top !== window) return;
  const host = location.hostname;
  const glass = "var(--webpad-glass)";
  const vars = names => names.map(n => `${n}: ${glass} !important;`).join(" ");
  const byApp = [
    [/whatsapp\.com$/, ["--app-background", "--app-background-stripe", "--panel-background", "--panel-header-background",
      "--conversation-panel-background", "--conversation-header-background", "--background-default", "--background-default-hover",
      "--compose-panel-background", "--rich-text-panel-background", "--intro-background", "--search-container-background"]],
    [/telegram\.org$/, ["--color-background", "--color-background-secondary", "--color-chat-hover", "--color-background-compact-menu"]],
    [/messenger\.com$/, ["--web-wash", "--surface-background", "--wash", "--primary-background", "--messenger-card-background"]],
    [/instagram\.com$/, ["--ig-primary-background", "--ig-secondary-background", "--ig-banner-background"]],
    [/teams\.(microsoft|live)\.com$/, ["--colorNeutralBackground1", "--colorNeutralBackground2", "--colorNeutralBackground3",
      "--colorNeutralBackground4", "--colorNeutralBackgroundCanvas", "--colorSubtleBackground"]],
  ];
  const app = byApp.find(([re]) => re.test(host));
  const css = `
    :root { --webpad-glass: rgba(255, 255, 255, 0.42); }
    @media (prefers-color-scheme: dark) { :root { --webpad-glass: rgba(18, 19, 23, 0.45); } }
    html, body { background: transparent !important; }
    ${app ? `:root, body, body[class], [data-theme], .fui-FluentProvider, .theme-dark, .theme-light { ${vars(app[1])} }` : ""}`;
  const put = () => {
    let s = document.getElementById("webpad-glass");
    if (!s) { s = document.createElement("style"); s.id = "webpad-glass"; s.textContent = css; }
    (document.head || document.documentElement).appendChild(s); // last, so it wins over the app's own sheets
  };
  if (document.documentElement) put();
  document.addEventListener("DOMContentLoaded", put);
  window.addEventListener("load", put);
})();
