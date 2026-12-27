import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/yomiri-theme.css";
import { App } from "./App";
import { appLocale, setAppLocale } from "./lib/i18n";
import { useYomiriStore } from "./store/useYomiriStore";

function applyLanguage(locale: string) {
  setAppLocale(locale);
  document.documentElement.lang = appLocale;
}

applyLanguage(useYomiriStore.getState().settings.locale);
useYomiriStore.subscribe(({ settings }, previous) => {
  if (settings.locale !== previous.settings.locale)
    applyLanguage(settings.locale);
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
