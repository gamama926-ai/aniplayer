(() => {
  const STORAGE_SETTINGS = "aniplayer.settings.v1";
  const STORAGE_HISTORY = "aniplayer.history.v1";
  const STORAGE_WATCHED = "aniplayer.watched.v1";

  const $ = (id) => document.getElementById(id);

  const els = {
    homeView: $("homeView"),
    historyView: $("historyView"),
    searchView: $("searchView"),
    watchView: $("watchView"),
    brandBtn: $("brandBtn"),
    navHomeBtn: $("navHomeBtn"),
    navHistoryBtn: $("navHistoryBtn"),
    searchForm: $("searchForm"),
    searchInput: $("searchInput"),
    searchClearBtn: $("searchClearBtn"),
    settingsBtn: $("settingsBtn"),
    continueSection: $("continueSection"),
    continueGrid: $("continueGrid"),
    openAllHistoryBtn: $("openAllHistoryBtn"),
    clearHistoryBtn: $("clearHistoryBtn"),
    historyTitle: $("historyTitle"),
    historyEmpty: $("historyEmpty"),
    historyFullGrid: $("historyFullGrid"),
    clearHistoryFullBtn: $("clearHistoryFullBtn"),
    backFromHistoryBtn: $("backFromHistoryBtn"),
    latestRuGrid: $("latestRuGrid"),
    trendingGrid: $("trendingGrid"),
    searchTitle: $("searchTitle"),
    searchStatus: $("searchStatus"),
    searchGrid: $("searchGrid"),
    backFromSearchBtn: $("backFromSearchBtn"),
    backFromWatchBtn: $("backFromWatchBtn"),
    watchBreadcrumb: $("watchBreadcrumb"),
    videoStage: $("videoStage"),
    videoEl: $("videoEl"),
    kodikFrame: $("kodikFrame"),
    playerOverlay: $("playerOverlay"),
    playerOverlayText: $("playerOverlayText"),
    skipBtn: $("skipBtn"),
    badgeRu: $("badgeRu"),
    badgeEngDub: $("badgeEngDub"),
    badgeEngSub: $("badgeEngSub"),
    badgeKodik: $("badgeKodik"),
    controlsBar: $("controlsBar"),
    prevEpBtn: $("prevEpBtn"),
    nextEpBtn: $("nextEpBtn"),
    autoNextToggle: $("autoNextToggle"),
    audioTrackWrap: $("audioTrackWrap"),
    audioTrackSelect: $("audioTrackSelect"),
    qualityWrap: $("qualityWrap"),
    qualitySelect: $("qualitySelect"),
    subtitleWrap: $("subtitleWrap"),
    subtitleSelect: $("subtitleSelect"),
    speedSelect: $("speedSelect"),
    kodikPanel: $("kodikPanel"),
    playerNotice: $("playerNotice"),
    episodesTitle: $("episodesTitle"),
    epRangeSelect: $("epRangeSelect"),
    epFilterInput: $("epFilterInput"),
    episodesGrid: $("episodesGrid"),
    infoPoster: $("infoPoster"),
    infoTitleRu: $("infoTitleRu"),
    infoTitleEn: $("infoTitleEn"),
    infoMeta: $("infoMeta"),
    infoGenres: $("infoGenres"),
    infoDesc: $("infoDesc"),
    settingsModal: $("settingsModal"),
    settingsBackdrop: $("settingsBackdrop"),
    closeSettingsBtn: $("closeSettingsBtn"),
    prefModeSelect: $("prefModeSelect"),
    kodikTokenInput: $("kodikTokenInput"),
    consumetUrlInput: $("consumetUrlInput"),
    refreshHealthBtn: $("refreshHealthBtn"),
    healthList: $("healthList"),
    saveSettingsBtn: $("saveSettingsBtn"),
    toast: $("toast"),
  };

  const state = {
    view: "home",
    prevView: "home",
    hls: null,
    anime: null,
    mode: "ru_dub",
    currentEpNum: 1,
    activeAniZoneKey: null,
    activeAniZoneStream: null,
    activeEngAudioIdx: -1,
    activeEngQuality: "auto",
    activeRuQuality: "1080",
    activeSubIdx: -1,
    lastMediaRecoverAt: 0,
    activeChapters: { opening: null, ending: null },
    skipTarget: null,
    kodikResults: [],
    selectedKodikIdx: 0,
    epRangeIdx: 0,
    epFilter: "",
    saveTimer: 0,
    syncTimer: null,
    toastTimer: null,
    settings: loadJson(STORAGE_SETTINGS, {
      defaultMode: "ru_dub",
      kodikToken: "",
      consumetUrl: "",
    }),
    history: loadJson(STORAGE_HISTORY, []),
    watched: loadJson(STORAGE_WATCHED, {}),
  };

  function loadJson(key, fallback) {
    try {
      const raw = localStorage.getItem(key);
      return raw ? JSON.parse(raw) : fallback;
    } catch {
      return fallback;
    }
  }

  function saveJson(key, val) {
    try {
      localStorage.setItem(key, JSON.stringify(val));
    } catch {
      // Ignore storage quota errors
    }
  }

  function statePayload() {
    return {
      settings: state.settings,
      history: state.history,
      watched: state.watched,
    };
  }

  function persistStateNow(useBeacon = false) {
    clearTimeout(state.syncTimer);
    state.syncTimer = null;
    saveJson(STORAGE_SETTINGS, state.settings);
    saveJson(STORAGE_HISTORY, state.history);
    saveJson(STORAGE_WATCHED, state.watched);

    const body = JSON.stringify(statePayload());
    if (useBeacon && navigator.sendBeacon) {
      navigator.sendBeacon("/api/state", new Blob([body], { type: "application/json" }));
      return;
    }
    fetch("/api/state", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body,
      keepalive: true,
    }).catch(() => {});
  }

  function scheduleStateSync() {
    saveJson(STORAGE_SETTINGS, state.settings);
    saveJson(STORAGE_HISTORY, state.history);
    saveJson(STORAGE_WATCHED, state.watched);
    clearTimeout(state.syncTimer);
    state.syncTimer = setTimeout(() => persistStateNow(false), 600);
  }

  async function hydrateStateFromDisk() {
    try {
      const remote = await apiGet("/api/state");
      const remoteHasData =
        (Array.isArray(remote.history) && remote.history.length > 0) ||
        (remote.watched && Object.keys(remote.watched).length > 0) ||
        Boolean(remote.settings?.kodikToken || remote.settings?.consumetUrl) ||
        (remote.settings?.defaultMode && remote.settings.defaultMode !== "ru_dub");

      const localHasData =
        state.history.length > 0 ||
        Object.keys(state.watched).length > 0 ||
        Boolean(state.settings?.kodikToken || state.settings?.consumetUrl);

      if (remoteHasData) {
        state.settings = {
          defaultMode: remote.settings?.defaultMode || "ru_dub",
          kodikToken: remote.settings?.kodikToken || "",
          consumetUrl: remote.settings?.consumetUrl || "",
        };
        state.history = Array.isArray(remote.history) ? remote.history : [];
        state.watched = remote.watched && typeof remote.watched === "object" ? remote.watched : {};
        saveJson(STORAGE_SETTINGS, state.settings);
        saveJson(STORAGE_HISTORY, state.history);
        saveJson(STORAGE_WATCHED, state.watched);
      } else if (localHasData) {
        persistStateNow(false);
      }
    } catch {
      // Fall back to localStorage silently
    }
  }

  function apiHeaders() {
    const headers = {};
    if (state.settings.kodikToken) {
      headers["X-Kodik-Token"] = state.settings.kodikToken.trim();
    }
    if (state.settings.consumetUrl) {
      headers["X-Consumet-Url"] = state.settings.consumetUrl.trim();
    }
    return headers;
  }

  async function apiGet(url) {
    const res = await fetch(url, { headers: apiHeaders() });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.error || `HTTP ${res.status}`);
    }
    return data;
  }

  function showToast(msg) {
    els.toast.textContent = msg;
    els.toast.classList.remove("hidden");
    clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => els.toast.classList.add("hidden"), 2500);
  }

  function setOverlay(visible, text = "Загрузка...") {
    els.playerOverlayText.textContent = text;
    els.playerOverlay.classList.toggle("hidden", !visible);
  }

  function setNotice(msg) {
    if (!msg) {
      els.playerNotice.classList.add("hidden");
      els.playerNotice.textContent = "";
    } else {
      els.playerNotice.textContent = msg;
      els.playerNotice.classList.remove("hidden");
    }
  }

  function updateWindowTitle() {
    if (state.view === "watch" && state.anime) {
      document.title = `AniPlayer — ${state.anime.meta.displayTitle} • Серия ${state.currentEpNum}`;
    } else if (state.view === "history") {
      document.title = "AniPlayer — История";
    } else {
      document.title = "AniPlayer";
    }
  }

  function switchView(view) {
    if (view !== state.view && view === "watch") {
      state.prevView = state.view;
    }
    state.view = view;
    els.homeView.classList.toggle("hidden", view !== "home");
    els.historyView.classList.toggle("hidden", view !== "history");
    els.searchView.classList.toggle("hidden", view !== "search");
    els.watchView.classList.toggle("hidden", view !== "watch");
    els.navHomeBtn.classList.toggle("active", view === "home");
    els.navHistoryBtn.classList.toggle("active", view === "history");
    if (view !== "watch") {
      destroyPlayback();
    }
    if (view === "history") {
      renderFullHistory();
    }
    if (view === "home") {
      renderHistoryRow();
    }
    updateWindowTitle();
  }

  function destroyPlayback() {
    if (state.hls) {
      state.hls.destroy();
      state.hls = null;
    }
    els.videoEl.pause();
    els.videoEl.removeAttribute("src");
    els.videoEl.querySelectorAll("track").forEach((t) => t.remove());
    els.videoEl.load();
    els.kodikFrame.src = "about:blank";
    els.kodikFrame.classList.add("hidden");
    els.videoEl.classList.remove("hidden");
    els.skipBtn.classList.add("hidden");
    state.activeAniZoneKey = null;
    state.activeAniZoneStream = null;
    state.activeEngAudioIdx = -1;
    state.activeSubIdx = -1;
    state.activeChapters = { opening: null, ending: null };
    state.skipTarget = null;
  }

  function formatTime(sec) {
    sec = Math.max(0, Math.floor(sec || 0));
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${m}:${String(s).padStart(2, "0")}`;
  }

  function formatDate(ts) {
    if (!ts) return "";
    try {
      const d = new Date(ts);
      return d.toLocaleDateString("ru-RU", { day: "2-digit", month: "short" });
    } catch {
      return "";
    }
  }

  function modeLabel(mode) {
    switch (mode) {
      case "ru_dub": return "RU Дубляж";
      case "eng_dub": return "ENG Dub";
      case "eng_sub": return "Оригинал + Сабы";
      case "kodik": return "Kodik";
      default: return mode;
    }
  }

  function animeHistoryKey(meta) {
    return (
      (meta.malId && `mal:${meta.malId}`) ||
      (meta.anilibertyId && `al:${meta.anilibertyId}`) ||
      (meta.anizoneSlug && `az:${meta.anizoneSlug}`) ||
      meta.displayTitle
    );
  }

  function renderSkeletons(container, count = 8) {
    container.innerHTML = Array.from({ length: count })
      .map(() => '<div class="skeleton"></div>')
      .join("");
  }

  function escapeHtml(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function escapeAttr(str) {
    return escapeHtml(str);
  }

  function createCardElement(card) {
    const el = document.createElement("article");
    el.className = "anime-card";
    const title = card.titleRu || card.titleEn || card.titleRomaji || "Аниме";
    const subParts = [];
    if (card.year) subParts.push(card.year);
    if (card.episodesCount) subParts.push(`${card.episodesCount} сер.`);
    if (card.type) subParts.push(card.type);

    const leftBadges = [];
    if (card.hasAniLiberty || card.anilibertyId) {
      leftBadges.push('<span class="badge badge-ru">RU</span>');
    }
    if (card.hasAniZone || card.anizoneSlug) {
      leftBadges.push('<span class="badge badge-eng">ENG</span>');
    }

    el.innerHTML = `
      <div class="card-poster-wrap">
        <img loading="lazy" src="${escapeAttr(card.poster || "")}" alt="${escapeAttr(title)}" />
        <div class="card-badges">
          <div class="badges-left">${leftBadges.join("")}</div>
          ${card.rating ? `<span class="badge badge-rating">★ ${card.rating}</span>` : ""}
        </div>
      </div>
      <div class="card-body">
        <div class="card-title">${escapeHtml(title)}</div>
        <div class="card-sub">${escapeHtml(subParts.join(" • ") || card.titleEn || "")}</div>
      </div>
    `;
    el.addEventListener("click", () => openAnime(card));
    return el;
  }

  function createHistoryCardElement(item, showDate = false) {
    const pct =
      item.duration > 0 ? Math.min(100, Math.round((item.time / item.duration) * 100)) : 0;
    const card = document.createElement("div");
    card.className = "history-card";
    const metaParts = [
      `Серия ${item.episode}`,
      modeLabel(item.mode),
      formatTime(item.time),
    ];
    if (showDate && item.updatedAt) {
      metaParts.push(formatDate(item.updatedAt));
    }
    card.innerHTML = `
      <img loading="lazy" src="${escapeAttr(item.poster || "")}" alt="" />
      <div class="history-info">
        <div class="history-title">${escapeHtml(item.title)}</div>
        <div class="history-meta">${escapeHtml(metaParts.join(" • "))}</div>
        <div class="progress-track"><div class="progress-fill" style="width:${pct}%"></div></div>
      </div>
      <button class="history-remove" type="button" title="Удалить из истории">✕</button>
    `;
    card.querySelector(".history-remove").addEventListener("click", (e) => {
      e.stopPropagation();
      removeHistoryItem(item.key);
    });
    card.addEventListener("click", () =>
      openAnime(
        {
          malId: item.malId,
          anilibertyId: item.anilibertyId,
          anilistId: item.anilistId,
          anizoneSlug: item.anizoneSlug,
          titleRu: item.titleRu,
          titleEn: item.titleEn,
        },
        { episode: item.episode, mode: item.mode, resumeTime: item.time }
      )
    );
    return card;
  }

  function removeHistoryItem(key) {
    state.history = state.history.filter((h) => h.key !== key);
    persistStateNow(false);
    renderHistoryRow();
    renderFullHistory();
  }

  function clearAllHistory() {
    state.history = [];
    persistStateNow(false);
    renderHistoryRow();
    renderFullHistory();
    showToast("История очищена");
  }

  function renderHistoryRow() {
    if (!state.history.length) {
      els.continueSection.classList.add("hidden");
      return;
    }
    els.continueSection.classList.remove("hidden");
    els.continueGrid.innerHTML = "";
    for (const item of state.history.slice(0, 6)) {
      els.continueGrid.appendChild(createHistoryCardElement(item, false));
    }
  }

  function renderFullHistory() {
    els.historyTitle.textContent = state.history.length
      ? `История просмотра (${state.history.length})`
      : "История просмотра";
    els.historyFullGrid.innerHTML = "";
    if (!state.history.length) {
      els.historyEmpty.classList.remove("hidden");
      return;
    }
    els.historyEmpty.classList.add("hidden");
    for (const item of state.history) {
      els.historyFullGrid.appendChild(createHistoryCardElement(item, true));
    }
  }

  async function loadHome() {
    await hydrateStateFromDisk();
    renderHistoryRow();
    renderSkeletons(els.latestRuGrid, 8);
    renderSkeletons(els.trendingGrid, 8);
    try {
      const data = await apiGet("/api/home");
      els.latestRuGrid.innerHTML = "";
      for (const item of data.latestRu || []) {
        els.latestRuGrid.appendChild(createCardElement(item));
      }
      els.trendingGrid.innerHTML = "";
      for (const item of data.trending || []) {
        els.trendingGrid.appendChild(createCardElement(item));
      }
    } catch (err) {
      els.latestRuGrid.innerHTML = `<div class="status-banner">Ошибка загрузки: ${escapeHtml(err.message)}</div>`;
      els.trendingGrid.innerHTML = "";
    }
  }

  async function runSearch(query) {
    const q = query.trim();
    if (!q) {
      switchView("home");
      return;
    }
    switchView("search");
    els.searchTitle.textContent = `Поиск: «${q}»`;
    els.searchStatus.classList.add("hidden");
    renderSkeletons(els.searchGrid, 10);

    try {
      const data = await apiGet(`/api/search?q=${encodeURIComponent(q)}`);
      const results = data.results || [];
      els.searchGrid.innerHTML = "";
      if (!results.length) {
        els.searchStatus.textContent = "Ничего не найдено. Попробуй другое название (на RU или ENG).";
        els.searchStatus.classList.remove("hidden");
        return;
      }
      for (const card of results) {
        els.searchGrid.appendChild(createCardElement(card));
      }
    } catch (err) {
      els.searchGrid.innerHTML = "";
      els.searchStatus.textContent = `Ошибка поиска: ${err.message}`;
      els.searchStatus.classList.remove("hidden");
    }
  }

  function updateModeBadges() {
    const anime = state.anime;
    if (!anime) return;
    const ruCount = anime.ruEpisodes.length;
    const engCount = anime.engEpisodes.length;

    els.badgeRu.textContent = ruCount ? `${ruCount} сер. • AniLibria` : "Нет в AniLibria";
    els.badgeEngDub.textContent = engCount ? `${engCount} сер. • AniZone` : "Не найдено";
    els.badgeEngSub.textContent = engCount ? `${engCount} сер. • AniZone` : "Не найдено";
    els.badgeKodik.textContent = state.settings.kodikToken ? "Выбрать студию" : "Нужен токен";

    document.querySelectorAll(".mode-btn").forEach((btn) => {
      const m = btn.dataset.mode;
      btn.classList.toggle("active", m === state.mode);
      const unavailable =
        (m === "ru_dub" && !ruCount) ||
        ((m === "eng_dub" || m === "eng_sub") && !engCount);
      btn.classList.toggle("unavailable", unavailable);
    });
  }

  function renderAnimeInfo() {
    const m = state.anime.meta;
    els.watchBreadcrumb.textContent = `${m.displayTitle}${m.titleEn && m.titleEn !== m.displayTitle ? " / " + m.titleEn : ""}`;
    els.infoPoster.src = m.poster || "";
    els.infoTitleRu.textContent = m.titleRu || m.titleEn || "Аниме";
    els.infoTitleEn.textContent = m.titleEn && m.titleEn !== m.titleRu ? m.titleEn : (m.titleRomaji || "");

    const parts = [];
    if (m.rating) parts.push(`★ ${m.rating}`);
    if (m.year) parts.push(m.year);
    if (m.type) parts.push(m.type);
    els.infoMeta.textContent = parts.join(" • ");

    els.infoGenres.innerHTML = (m.genres || [])
      .map((g) => `<span class="genre-chip">${escapeHtml(g)}</span>`)
      .join("");
    els.infoDesc.textContent = m.descriptionRu || m.descriptionEn || "Описание отсутствует.";
  }

  function activeEpisodeList() {
    if (!state.anime) return [];
    if (state.mode === "ru_dub") {
      return state.anime.ruEpisodes.map((ep) => ({
        number: ep.ordinal,
        title: ep.name || `Серия ${ep.ordinal}`,
      }));
    }
    if (state.mode === "eng_dub" || state.mode === "eng_sub") {
      return state.anime.engEpisodes.map((ep) => ({
        number: ep.number,
        title: ep.title || `Episode ${ep.number}`,
        slug: ep.slug,
      }));
    }
    const maxLen = Math.max(state.anime.ruEpisodes.length, state.anime.engEpisodes.length);
    return Array.from({ length: maxLen }, (_, i) => ({ number: i + 1, title: `Серия ${i + 1}` }));
  }

  function renderEpisodes() {
    const list = activeEpisodeList();
    const total = list.length;
    els.episodesTitle.textContent = total ? `Серии (${total})` : "Серии";

    if (total > 100) {
      const chunkSize = 50;
      const chunks = Math.ceil(total / chunkSize);
      if (state.epRangeIdx >= chunks) state.epRangeIdx = 0;
      els.epRangeSelect.classList.remove("hidden");
      els.epRangeSelect.innerHTML = Array.from({ length: chunks }, (_, idx) => {
        const start = list[idx * chunkSize]?.number ?? idx * chunkSize + 1;
        const end = list[Math.min((idx + 1) * chunkSize, total) - 1]?.number ?? (idx + 1) * chunkSize;
        return `<option value="${idx}" ${idx === state.epRangeIdx ? "selected" : ""}>${start}–${end}</option>`;
      }).join("");
    } else {
      els.epRangeSelect.classList.add("hidden");
      state.epRangeIdx = 0;
    }

    let visible = list;
    if (state.epFilter.trim()) {
      const q = state.epFilter.trim().toLowerCase();
      visible = list.filter(
        (ep) => String(ep.number).includes(q) || (ep.title || "").toLowerCase().includes(q)
      );
    } else if (total > 100) {
      const start = state.epRangeIdx * 50;
      visible = list.slice(start, start + 50);
    }

    const hKey = animeHistoryKey(state.anime.meta);
    const watchedSet = new Set(state.watched[hKey] || []);

    els.episodesGrid.innerHTML = "";
    if (!visible.length) {
      els.episodesGrid.innerHTML = '<div style="grid-column:1/-1;color:var(--muted);font-size:13px;">Нет доступных серий для выбранного источника.</div>';
      return;
    }

    for (const ep of visible) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ep-btn";
      if (ep.number === state.currentEpNum) btn.classList.add("active");
      if (watchedSet.has(ep.number)) btn.classList.add("watched");
      btn.title = ep.title || `Серия ${ep.number}`;
      btn.innerHTML = `<span class="ep-num">${ep.number}</span><span class="ep-sub">серия</span>`;
      btn.addEventListener("click", () => selectEpisode(ep.number));
      els.episodesGrid.appendChild(btn);
    }

    const curIdx = list.findIndex((e) => e.number === state.currentEpNum);
    els.prevEpBtn.disabled = curIdx <= 0;
    els.nextEpBtn.disabled = curIdx === -1 || curIdx >= list.length - 1;
  }

  async function openAnime(card, opts = {}) {
    switchView("watch");
    destroyPlayback();
    setNotice("");
    setOverlay(true, "Поиск источников RU и ENG...");
    els.episodesGrid.innerHTML = "";
    els.kodikPanel.classList.add("hidden");
    state.kodikResults = [];
    state.epRangeIdx = 0;
    state.epFilter = "";
    els.epFilterInput.value = "";

    const sp = new URLSearchParams();
    if (card.anilibertyId) sp.set("anilibertyId", String(card.anilibertyId));
    if (card.anizoneSlug) sp.set("anizoneSlug", card.anizoneSlug);
    if (card.malId) sp.set("malId", String(card.malId));
    if (card.anilistId) sp.set("anilistId", String(card.anilistId));
    if (card.titleEn) sp.set("titleEn", card.titleEn);
    if (card.titleRu) sp.set("titleRu", card.titleRu);

    try {
      const resolved = await apiGet(`/api/anime/resolve?${sp.toString()}`);
      state.anime = resolved;

      const pref = opts.mode || state.settings.defaultMode || "ru_dub";
      if (pref === "ru_dub" && resolved.ruEpisodes.length) {
        state.mode = "ru_dub";
      } else if ((pref === "eng_dub" || pref === "eng_sub") && resolved.engEpisodes.length) {
        state.mode = pref;
      } else if (resolved.ruEpisodes.length) {
        state.mode = "ru_dub";
      } else if (resolved.engEpisodes.length) {
        state.mode = pref === "eng_sub" ? "eng_sub" : "eng_dub";
      } else {
        state.mode = pref;
      }

      const list = activeEpisodeList();
      state.currentEpNum = opts.episode || list[0]?.number || 1;
      if (list.length && !list.some((e) => e.number === state.currentEpNum)) {
        state.currentEpNum = list[0].number;
      }

      renderAnimeInfo();
      updateModeBadges();
      renderEpisodes();
      updateWindowTitle();

      await loadCurrentStream(opts.resumeTime || 0);
    } catch (err) {
      setOverlay(false);
      setNotice(`Ошибка загрузки аниме: ${err.message}`);
    }
  }

  async function selectEpisode(epNum) {
    if (!state.anime) return;
    state.currentEpNum = epNum;
    renderEpisodes();
    updateWindowTitle();
    await loadCurrentStream(0);
  }

  async function switchMode(newMode) {
    if (!state.anime) return;
    const prevMode = state.mode;
    const resumeTime =
      prevMode !== "kodik" && Number.isFinite(els.videoEl.currentTime)
        ? els.videoEl.currentTime
        : 0;

    state.mode = newMode;
    updateModeBadges();
    renderEpisodes();

    // Instant switch within the same AniZone episode (no API re-fetch)
    if (
      (prevMode === "eng_dub" || prevMode === "eng_sub") &&
      (newMode === "eng_dub" || newMode === "eng_sub") &&
      state.activeAniZoneStream
    ) {
      const stream = state.activeAniZoneStream;
      const targetAudioIdx = pickEngAudioIndex(stream, newMode);
      const subIdx = pickDefaultSubtitleIndex(stream.subtitles || [], newMode);
      state.activeEngAudioIdx = targetAudioIdx;
      els.audioTrackSelect.value = String(targetAudioIdx);
      els.subtitleSelect.value = String(subIdx);
      reloadAniZoneStream(stream, resumeTime, subIdx);
      saveProgress(true);
      showToast(`Переключено: ${modeLabel(newMode)}`);
      return;
    }

    await loadCurrentStream(resumeTime);
  }

  function clearTracks() {
    els.videoEl.querySelectorAll("track").forEach((t) => t.remove());
    els.subtitleWrap.classList.add("hidden");
    els.subtitleSelect.innerHTML = "";
  }

  function populateRuQualitySelect(ep) {
    const options = [];
    for (const q of ["1080", "720", "480"]) {
      if (ep.proxiedHls[q]) {
        options.push({ key: q, label: `${q}p`, url: ep.proxiedHls[q] });
      }
    }
    if (!options.length) return null;

    if (!options.some((o) => o.key === state.activeRuQuality)) {
      state.activeRuQuality = options[0].key;
    }

    els.qualityWrap.classList.remove("hidden");
    els.qualitySelect.innerHTML = options
      .map((o) => `<option value="${o.key}" ${o.key === state.activeRuQuality ? "selected" : ""}>${o.label}</option>`)
      .join("");
    els.qualitySelect.onchange = () => {
      const selected = options.find((o) => o.key === els.qualitySelect.value);
      if (selected) {
        state.activeRuQuality = selected.key;
        const curTime = els.videoEl.currentTime || 0;
        attachHlsSource(selected.url, curTime, true);
        showToast(`Качество: ${selected.label}`);
      }
    };
    return options.find((o) => o.key === state.activeRuQuality) || options[0];
  }

  function supportsNativeHls() {
    const can = els.videoEl.canPlayType("application/vnd.apple.mpegurl");
    return can === "probably" || can === "maybe";
  }

  function buildAniZoneUrl(baseMasterUrl, audioIdx, quality) {
    let url = baseMasterUrl;
    if (Number.isInteger(audioIdx) && audioIdx >= 0) {
      url += `&audioIndex=${encodeURIComponent(String(audioIdx))}`;
    }
    if (quality && quality !== "auto") {
      url += `&quality=${encodeURIComponent(String(quality))}`;
    }
    return url;
  }

  function pickEngAudioIndex(stream, mode) {
    const tracks = stream.audioTracks?.tracks || [];
    if (!tracks.length) return -1;
    let idx = -1;
    if (mode === "eng_dub") {
      idx = tracks.findIndex(
        (t) => /^en\b/i.test(t.language || "") || /\benglish\b/i.test(t.name || "")
      );
      if (idx === -1) {
        setNotice("Для этой серии нет английской озвучки — включён оригинал.");
        idx = tracks.findIndex(
          (t) => /^ja|^jp/i.test(t.language || "") || /japanese/i.test(t.name || "")
        );
      } else {
        setNotice("");
      }
    } else {
      idx = tracks.findIndex(
        (t) => /^ja\b|^jp\b/i.test(t.language || "") || /\bjapanese\b/i.test(t.name || "")
      );
      setNotice("");
    }
    return idx === -1 ? 0 : idx;
  }

  function pickDefaultSubtitleIndex(subs, mode) {
    if (!subs.length) return -1;
    if (mode === "eng_sub") {
      let idx = subs.findIndex((s) => /^ru\b/i.test(s.language) && !s.isForced);
      if (idx === -1) idx = subs.findIndex((s) => /^en\b/i.test(s.language) && !s.isForced);
      if (idx === -1) idx = subs.findIndex((s) => s.isDefault);
      return idx;
    }
    return subs.findIndex((s) => /^en\b/i.test(s.language) && s.isForced);
  }

  function setActiveSubtitle(subs, idx) {
    state.activeSubIdx = idx;
    els.videoEl.querySelectorAll("track").forEach((t) => t.remove());
    if (!subs || idx < 0 || idx >= subs.length) return;
    const s = subs[idx];
    const track = document.createElement("track");
    track.kind = "subtitles";
    track.label = s.title;
    track.srclang = s.language || "en";
    track.src = s.proxiedUrl;
    track.default = true;
    els.videoEl.appendChild(track);
    setTimeout(() => {
      const tracks = els.videoEl.textTracks;
      if (tracks && tracks.length > 0) {
        tracks[0].mode = "showing";
      }
    }, 60);
  }

  function attachHlsSource(url, resumeTime = 0, autoPlay = true, onManifestParsed = null) {
    if (state.hls) {
      state.hls.destroy();
      state.hls = null;
    }
    const video = els.videoEl;
    video.classList.remove("hidden");
    els.kodikFrame.classList.add("hidden");
    els.kodikFrame.src = "about:blank";
    els.controlsBar.classList.remove("hidden");

    const seekAndPlay = (usedStartPosition = false) => {
      if (
        !usedStartPosition &&
        resumeTime > 2 &&
        Number.isFinite(resumeTime) &&
        Math.abs((video.currentTime || 0) - resumeTime) > 2
      ) {
        try {
          video.currentTime = resumeTime;
        } catch {
          // Ignore seek errors before ready
        }
      }
      video.playbackRate = Number(els.speedSelect.value) || 1;
      if (autoPlay) {
        video.play().catch(() => {});
      }
      setOverlay(false);
    };

    // Prefer hls.js when supported (clean MSE seeking in Firefox/Chromium with VA-API);
    // fall back to native HLS (Safari).
    if (window.Hls && window.Hls.isSupported()) {
      const startPos = resumeTime > 2 && Number.isFinite(resumeTime) ? resumeTime : -1;
      const hls = new window.Hls({
        enableWorker: true,
        startPosition: startPos,
        maxBufferLength: 20,
        maxMaxBufferLength: 40,
        backBufferLength: 30,
      });
      state.hls = hls;
      hls.loadSource(url);
      hls.attachMedia(video);

      hls.on(window.Hls.Events.MANIFEST_PARSED, (_e, data) => {
        if (onManifestParsed) onManifestParsed(hls, data);
        seekAndPlay(startPos > 0);
      });

      video.addEventListener("canplay", () => setOverlay(false), { once: true });
      video.addEventListener("playing", () => setOverlay(false), { once: true });
      video.addEventListener("seeked", () => setOverlay(false), { once: true });

      hls.on(window.Hls.Events.ERROR, (_e, data) => {
        if (data.fatal) {
          console.error("[hls] fatal error:", data);
          if (data.type === window.Hls.ErrorTypes.NETWORK_ERROR) {
            setNotice("Сетевая ошибка при загрузке видео. Попробуйте другую озвучку или серию.");
            hls.startLoad();
          } else if (data.type === window.Hls.ErrorTypes.MEDIA_ERROR) {
            const now = Date.now();
            if (now - state.lastMediaRecoverAt > 3000) {
              state.lastMediaRecoverAt = now;
              hls.recoverMediaError();
            } else {
              setOverlay(false);
              setNotice("Ошибка декодирования потока. Попробуйте переключить качество или озвучку.");
              hls.destroy();
              state.hls = null;
            }
          } else {
            setOverlay(false);
            setNotice("Не удалось воспроизвести поток. Попробуйте другой источник.");
            hls.destroy();
            state.hls = null;
          }
        }
      });
      return;
    }

    if (supportsNativeHls()) {
      let handled = false;
      const done = () => {
        if (handled) return;
        handled = true;
        if (onManifestParsed) onManifestParsed(null, null);
        seekAndPlay(false);
      };
      video.src = url;
      video.addEventListener("loadedmetadata", done, { once: true });
      video.addEventListener("canplay", done, { once: true });
      video.addEventListener("playing", () => setOverlay(false), { once: true });
      video.addEventListener("seeked", () => setOverlay(false), { once: true });
      video.load();
      return;
    }

    setOverlay(false);
    setNotice("Движок не поддерживает HLS.");
  }

  function setupAniZoneSelectors(stream, selectedAudioIdx, selectedSubIdx) {
    const tracks = stream.audioTracks?.tracks || [];
    if (tracks.length > 0) {
      els.audioTrackWrap.classList.remove("hidden");
      els.audioTrackSelect.innerHTML = tracks
        .map((t, i) => `<option value="${i}">${escapeHtml(t.name || t.lang || `Track ${i + 1}`)}</option>`)
        .join("");
      els.audioTrackSelect.value = String(Math.max(0, selectedAudioIdx));
      els.audioTrackSelect.onchange = () => {
        const idx = Number(els.audioTrackSelect.value);
        state.activeEngAudioIdx = idx;
        const curTime = els.videoEl.currentTime || 0;
        reloadAniZoneStream(stream, curTime, state.activeSubIdx);
        showToast(`Аудио: ${tracks[idx]?.name || idx}`);
      };
    } else {
      els.audioTrackWrap.classList.add("hidden");
    }

    const qualities = Array.isArray(stream.qualities) ? stream.qualities : [];
    if (qualities.length > 0) {
      if (state.activeEngQuality !== "auto" && !qualities.includes(Number(state.activeEngQuality))) {
        state.activeEngQuality = "auto";
      }
      els.qualityWrap.classList.remove("hidden");
      els.qualitySelect.innerHTML =
        `<option value="auto">Авто</option>` +
        qualities.map((h) => `<option value="${h}">${h}p</option>`).join("");
      els.qualitySelect.value = String(state.activeEngQuality);
      els.qualitySelect.onchange = () => {
        const val = els.qualitySelect.value;
        state.activeEngQuality = val;
        if (state.hls) {
          if (val === "auto") {
            state.hls.currentLevel = -1;
          } else {
            const targetH = Number(val);
            const lvlIdx = state.hls.levels.findIndex((l) => l.height === targetH);
            state.hls.currentLevel = lvlIdx;
          }
        } else {
          const curTime = els.videoEl.currentTime || 0;
          reloadAniZoneStream(stream, curTime, state.activeSubIdx);
        }
        showToast(`Качество: ${val === "auto" ? "Авто" : val + "p"}`);
      };
    } else {
      els.qualityWrap.classList.add("hidden");
    }

    // Lazy single subtitle track — NEVER fetch all 59 .ass files!
    const subs = stream.subtitles || [];
    if (!subs.length) {
      els.subtitleWrap.classList.add("hidden");
      setActiveSubtitle([], -1);
      return;
    }
    els.subtitleWrap.classList.remove("hidden");
    els.subtitleSelect.innerHTML =
      `<option value="-1">Выкл</option>` +
      subs
        .map(
          (s, i) =>
            `<option value="${i}" ${i === selectedSubIdx ? "selected" : ""}>${escapeHtml(s.title)}</option>`
        )
        .join("");
    els.subtitleSelect.value = String(selectedSubIdx);
    els.subtitleSelect.onchange = () => {
      setActiveSubtitle(subs, Number(els.subtitleSelect.value));
    };
  }

  function reloadAniZoneStream(stream, resumeTime, subIdx) {
    // Keep all video resolutions when using hls.js so quality changes stay instant,
    // while filtering down to the single active audio track for clean seeking.
    const useQualityFilter = !(window.Hls && window.Hls.isSupported());
    const filteredUrl = buildAniZoneUrl(
      stream.masterUrl,
      state.activeEngAudioIdx,
      useQualityFilter ? state.activeEngQuality : "auto"
    );
    setOverlay(true, "Переключение потока...");
    setActiveSubtitle([], -1);
    attachHlsSource(filteredUrl, resumeTime, true, (hls) => {
      if (hls && state.activeEngQuality !== "auto") {
        const targetH = Number(state.activeEngQuality);
        const lvlIdx = hls.levels.findIndex((l) => l.height === targetH);
        if (lvlIdx !== -1) hls.currentLevel = lvlIdx;
      }
      setActiveSubtitle(stream.subtitles || [], subIdx);
    });
  }

  async function loadCurrentStream(resumeTime = 0) {
    if (!state.anime) return;
    setNotice("");
    els.kodikPanel.classList.add("hidden");

    if (state.mode === "kodik") {
      await loadKodikMode();
      return;
    }

    if (state.mode === "ru_dub") {
      const ep =
        state.anime.ruEpisodes.find((e) => e.ordinal === state.currentEpNum) ||
        state.anime.ruEpisodes[0];
      if (!ep) {
        destroyPlayback();
        setOverlay(false);
        setNotice("Этого аниме нет в озвучке AniLibria. Переключитесь на ENG Dub, Оригинал + Сабы или Kodik.");
        return;
      }
      state.currentEpNum = ep.ordinal;
      clearTracks();
      els.audioTrackWrap.classList.add("hidden");
      state.activeAniZoneKey = null;
      state.activeAniZoneStream = null;
      state.activeChapters = { opening: ep.opening || null, ending: ep.ending || null };

      const qObj = populateRuQualitySelect(ep);
      if (!qObj) {
        setOverlay(false);
        setNotice("HLS поток не найден для этой серии.");
        return;
      }
      setOverlay(true, `Загрузка RU дубляжа (серия ${ep.ordinal})...`);
      attachHlsSource(qObj.url, resumeTime, true);
      saveProgress(false);
      return;
    }

    const ep =
      state.anime.engEpisodes.find((e) => e.number === state.currentEpNum) ||
      state.anime.engEpisodes[0];
    if (!ep || !state.anime.anizoneSlug) {
      destroyPlayback();
      setOverlay(false);
      setNotice("Английский источник (AniZone) не найден для этого аниме.");
      return;
    }

    state.currentEpNum = ep.number;
    const key = `${state.anime.anizoneSlug}:${ep.slug}`;
    setOverlay(true, `Загрузка ${modeLabel(state.mode)} (серия ${ep.number})...`);

    try {
      const stream = await apiGet(
        `/api/eng/stream?slug=${encodeURIComponent(state.anime.anizoneSlug)}&ep=${encodeURIComponent(ep.slug)}`
      );
      state.activeAniZoneKey = key;
      state.activeAniZoneStream = stream;
      state.activeChapters = { opening: stream.opening || null, ending: stream.ending || null };

      const targetAudioIdx = pickEngAudioIndex(stream, state.mode);
      const targetSubIdx = pickDefaultSubtitleIndex(stream.subtitles || [], state.mode);
      state.activeEngAudioIdx = targetAudioIdx;

      setupAniZoneSelectors(stream, targetAudioIdx, targetSubIdx);
      setActiveSubtitle([], -1);

      // Always filter master playlist to single active audio track for clean seeking;
      // keep all video resolutions when using hls.js so quality switching stays instant.
      const useQualityFilter = !(window.Hls && window.Hls.isSupported());
      const sourceUrl = buildAniZoneUrl(
        stream.masterUrl,
        targetAudioIdx,
        useQualityFilter ? state.activeEngQuality : "auto"
      );

      attachHlsSource(sourceUrl, resumeTime, true, (hls) => {
        if (hls && state.activeEngQuality !== "auto") {
          const targetH = Number(state.activeEngQuality);
          const lvlIdx = hls.levels.findIndex((l) => l.height === targetH);
          if (lvlIdx !== -1) hls.currentLevel = lvlIdx;
        }
        setActiveSubtitle(stream.subtitles || [], targetSubIdx);
      });
      saveProgress(false);
    } catch (err) {
      setOverlay(false);
      setNotice(`Ошибка загрузки AniZone: ${err.message}`);
    }
  }

  async function loadKodikMode() {
    destroyPlayback();
    els.videoEl.classList.add("hidden");
    els.controlsBar.classList.add("hidden");
    els.kodikPanel.classList.remove("hidden");

    if (!state.settings.kodikToken) {
      els.kodikFrame.classList.add("hidden");
      els.kodikPanel.innerHTML =
        `<span style="font-size:13px;color:var(--muted);">Чтобы смотреть все русские озвучки через Kodik, добавьте API-токен в </span>
         <button class="kodik-chip active" type="button" id="openSettingsFromKodik">Настройках</button>`;
      $("openSettingsFromKodik")?.addEventListener("click", openSettings);
      return;
    }

    setOverlay(true, "Поиск озвучек Kodik...");
    try {
      const m = state.anime.meta;
      const sp = new URLSearchParams();
      if (m.malId) sp.set("malId", String(m.malId));
      sp.set("title", m.titleRu || m.titleEn || "");
      const data = await apiGet(`/api/kodik/search?${sp.toString()}`);
      setOverlay(false);

      state.kodikResults = data.results || [];
      if (!state.kodikResults.length) {
        els.kodikPanel.innerHTML = `<span style="color:var(--muted);font-size:13px;">Kodik ничего не нашёл для этого аниме.</span>`;
        return;
      }

      const renderKodikChips = () => {
        els.kodikPanel.innerHTML = "";
        state.kodikResults.forEach((item, idx) => {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `kodik-chip${idx === state.selectedKodikIdx ? " active" : ""}`;
          btn.textContent = `${item.translation}${item.episodesCount ? ` (${item.episodesCount})` : ""}`;
          btn.addEventListener("click", () => {
            state.selectedKodikIdx = idx;
            els.kodikFrame.src = item.link;
            renderKodikChips();
          });
          els.kodikPanel.appendChild(btn);
        });
      };

      state.selectedKodikIdx = 0;
      els.kodikFrame.classList.remove("hidden");
      els.kodikFrame.src = state.kodikResults[0].link;
      renderKodikChips();
    } catch (err) {
      setOverlay(false);
      els.kodikPanel.innerHTML = `<span style="color:var(--bad);font-size:13px;">Ошибка Kodik: ${escapeHtml(err.message)}</span>`;
    }
  }

  function updateSkipButton() {
    const t = els.videoEl.currentTime || 0;
    const { opening, ending } = state.activeChapters;
    if (opening && t >= opening.start && t < opening.stop - 2) {
      state.skipTarget = opening.stop;
      els.skipBtn.textContent = "Пропустить опенинг ⏭";
      els.skipBtn.classList.remove("hidden");
      return;
    }
    if (ending && t >= ending.start && t < ending.stop - 2) {
      state.skipTarget = ending.stop;
      els.skipBtn.textContent = "Пропустить эндинг ⏭";
      els.skipBtn.classList.remove("hidden");
      return;
    }
    state.skipTarget = null;
    els.skipBtn.classList.add("hidden");
  }

  function saveProgress(immediate = false) {
    if (!state.anime || state.mode === "kodik") return;
    const m = state.anime.meta;
    const key = animeHistoryKey(m);
    const entry = {
      key,
      malId: m.malId,
      anilibertyId: m.anilibertyId,
      anilistId: m.anilistId,
      anizoneSlug: m.anizoneSlug,
      titleRu: m.titleRu,
      titleEn: m.titleEn,
      title: m.displayTitle,
      poster: m.poster,
      episode: state.currentEpNum,
      mode: state.mode,
      time: Math.floor(els.videoEl.currentTime || 0),
      duration: Math.floor(els.videoEl.duration || 0),
      updatedAt: Date.now(),
    };
    state.history = [entry, ...state.history.filter((h) => h.key !== key)].slice(0, 100);

    if (entry.duration > 30 && entry.time / entry.duration > 0.85) {
      const list = new Set(state.watched[key] || []);
      if (!list.has(state.currentEpNum)) {
        list.add(state.currentEpNum);
        state.watched[key] = Array.from(list);
        renderEpisodes();
      }
    }

    if (immediate) {
      persistStateNow(false);
    } else {
      scheduleStateSync();
    }
  }

  function playStep(delta) {
    const list = activeEpisodeList();
    const idx = list.findIndex((e) => e.number === state.currentEpNum);
    if (idx === -1) return;
    const next = list[idx + delta];
    if (next) selectEpisode(next.number);
  }

  async function refreshHealth() {
    els.healthList.innerHTML = "Проверка...";
    try {
      const data = await apiGet("/api/health");
      const rows = Object.values(data.providers || {}).map((p) => {
        const cls = p.ok ? "dot-ok" : p.configured === false ? "dot-warn" : "dot-bad";
        const statusText = p.ok
          ? "Онлайн"
          : p.configured === false
            ? "Не настроен"
            : "Недоступен";
        return `<div class="health-row"><span><i class="dot ${cls}"></i>${escapeHtml(p.label)}</span><strong>${statusText}</strong></div>`;
      });
      els.healthList.innerHTML = rows.join("");
    } catch (err) {
      els.healthList.textContent = `Ошибка проверки: ${err.message}`;
    }
  }

  function openSettings() {
    els.prefModeSelect.value = state.settings.defaultMode || "ru_dub";
    els.kodikTokenInput.value = state.settings.kodikToken || "";
    els.consumetUrlInput.value = state.settings.consumetUrl || "";
    els.settingsModal.classList.remove("hidden");
    refreshHealth();
  }

  function closeSettings() {
    els.settingsModal.classList.add("hidden");
  }

  // WIRE EVENTS
  els.brandBtn.addEventListener("click", () => switchView("home"));
  els.navHomeBtn.addEventListener("click", () => switchView("home"));
  els.navHistoryBtn.addEventListener("click", () => switchView("history"));
  els.openAllHistoryBtn.addEventListener("click", () => switchView("history"));
  els.backFromHistoryBtn.addEventListener("click", () => switchView("home"));
  els.backFromSearchBtn.addEventListener("click", () => switchView("home"));

  els.backFromWatchBtn.addEventListener("click", () => {
    saveProgress(true);
    switchView(
      state.prevView === "search" || state.prevView === "history"
        ? state.prevView
        : "home"
    );
  });

  els.searchForm.addEventListener("submit", (e) => {
    e.preventDefault();
    runSearch(els.searchInput.value);
  });

  els.searchInput.addEventListener("input", () => {
    els.searchClearBtn.classList.toggle("hidden", !els.searchInput.value);
  });

  els.searchClearBtn.addEventListener("click", () => {
    els.searchInput.value = "";
    els.searchClearBtn.classList.add("hidden");
    switchView("home");
  });

  els.clearHistoryBtn.addEventListener("click", clearAllHistory);
  els.clearHistoryFullBtn.addEventListener("click", clearAllHistory);

  document.querySelectorAll(".mode-btn").forEach((btn) => {
    btn.addEventListener("click", () => switchMode(btn.dataset.mode));
  });

  els.prevEpBtn.addEventListener("click", () => playStep(-1));
  els.nextEpBtn.addEventListener("click", () => playStep(1));

  els.speedSelect.addEventListener("change", () => {
    els.videoEl.playbackRate = Number(els.speedSelect.value) || 1;
  });

  els.skipBtn.addEventListener("click", () => {
    if (state.skipTarget !== null) {
      els.videoEl.currentTime = state.skipTarget;
      els.skipBtn.classList.add("hidden");
    }
  });

  els.epRangeSelect.addEventListener("change", () => {
    state.epRangeIdx = Number(els.epRangeSelect.value) || 0;
    renderEpisodes();
  });

  els.epFilterInput.addEventListener("input", () => {
    state.epFilter = els.epFilterInput.value;
    renderEpisodes();
  });

  els.videoEl.addEventListener("timeupdate", () => {
    updateSkipButton();
    const now = Date.now();
    if (now - state.saveTimer > 4000) {
      state.saveTimer = now;
      saveProgress(false);
    }
  });

  els.videoEl.addEventListener("pause", () => {
    saveProgress(true);
  });

  els.videoEl.addEventListener("ended", () => {
    saveProgress(true);
    if (els.autoNextToggle.checked) {
      playStep(1);
    }
  });

  els.videoEl.addEventListener("error", () => {
    if (!els.videoEl.getAttribute("src")) return;
    setOverlay(false);
    setNotice("Не удалось воспроизвести поток. Попробуйте другое качество или озвучку.");
  });

  window.addEventListener("beforeunload", () => {
    if (state.anime && state.mode !== "kodik") {
      const m = state.anime.meta;
      const key = animeHistoryKey(m);
      const entry = {
        key,
        malId: m.malId,
        anilibertyId: m.anilibertyId,
        anilistId: m.anilistId,
        anizoneSlug: m.anizoneSlug,
        titleRu: m.titleRu,
        titleEn: m.titleEn,
        title: m.displayTitle,
        poster: m.poster,
        episode: state.currentEpNum,
        mode: state.mode,
        time: Math.floor(els.videoEl.currentTime || 0),
        duration: Math.floor(els.videoEl.duration || 0),
        updatedAt: Date.now(),
      };
      state.history = [entry, ...state.history.filter((h) => h.key !== key)].slice(0, 100);
      persistStateNow(true);
    }
  });

  els.settingsBtn.addEventListener("click", openSettings);
  els.closeSettingsBtn.addEventListener("click", closeSettings);
  els.settingsBackdrop.addEventListener("click", closeSettings);
  els.refreshHealthBtn.addEventListener("click", refreshHealth);

  els.saveSettingsBtn.addEventListener("click", () => {
    state.settings = {
      defaultMode: els.prefModeSelect.value,
      kodikToken: els.kodikTokenInput.value.trim(),
      consumetUrl: els.consumetUrlInput.value.trim(),
    };
    persistStateNow(false);
    closeSettings();
    if (state.anime) updateModeBadges();
    showToast("Настройки сохранены");
  });

  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      els.searchInput.focus();
      els.searchInput.select();
      return;
    }

    if (e.key === "Escape" && !els.settingsModal.classList.contains("hidden")) {
      closeSettings();
      return;
    }

    if (state.view !== "watch" || state.mode === "kodik") return;
    const tag = (e.target?.tagName || "").toLowerCase();
    if (tag === "input" || tag === "textarea" || tag === "select") return;

    const v = els.videoEl;
    if (e.code === "Space" || e.key.toLowerCase() === "k") {
      e.preventDefault();
      v.paused ? v.play().catch(() => {}) : v.pause();
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      v.currentTime = Math.max(0, v.currentTime - 5);
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      v.currentTime = Math.min(v.duration || 0, v.currentTime + 5);
    } else if (e.key.toLowerCase() === "j") {
      v.currentTime = Math.max(0, v.currentTime - 10);
    } else if (e.key.toLowerCase() === "l") {
      v.currentTime = Math.min(v.duration || 0, v.currentTime + 10);
    } else if (e.key.toLowerCase() === "m") {
      v.muted = !v.muted;
    } else if (e.key.toLowerCase() === "f") {
      if (document.fullscreenElement) {
        document.exitFullscreen().catch(() => {});
      } else {
        els.videoStage.requestFullscreen?.().catch(() => {});
      }
    }
  });

  loadHome();
})();
