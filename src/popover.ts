import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { formatDays, formatDurationKorean } from "./format";
import type { AppPrefs, MenuBarSnapshot, MenuBarState, RecentDay, UpdateInfo } from "./types";

const app = document.querySelector<HTMLElement>("#app")!;

let snapshot: MenuBarSnapshot | null = null;
let prefs: AppPrefs | null = null;
let updateInfo: UpdateInfo | null = null;
let recentExpanded = false;
/** 최근 14일 막대에서 마지막으로 가리키거나 누른 날짜. null이면 오늘(기본값)을 보여준다. */
let activeRecentDate: string | null = null;
let settingsOpen = false;
let checkingUpdate = false;
let installingUpdate = false;
let actionError = "";

// main.ts와 같은 식이지만, main.ts를 모듈로 가져와 쓰지 않도록(그러면 그 파일의 최상위 부수효과가
// 함께 실행된다) 여기 그대로 둔다.
function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (character) => {
    const entities: Record<string, string> = {
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    };
    return entities[character];
  });
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error && typeof error.message === "string") return error.message;
  return error instanceof Error ? error.message : String(error);
}

/** "2026-12-10" → "12월 10일". */
function monthDayLabel(date: string): string {
  const [, month, day] = date.split("-").map(Number);
  return `${month}월 ${day}일`;
}

function refreshedAgoText(): string {
  if (!snapshot?.lastFetchedAt) return "불러오는 중…";
  const seconds = Math.max(0, Math.floor((Date.now() - new Date(snapshot.lastFetchedAt).getTime()) / 1000));
  if (seconds < 60) return `${seconds}초 전 갱신`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}분 전 갱신`;
  return `${Math.floor(minutes / 60)}시간 전 갱신`;
}

/** `remainingMin`을 "(45분 남음)" / "(1시간 45분 초과)" / "(퇴근 가능)"으로 보여준다. */
function remainingSuffix(state: MenuBarState): string {
  if (state.remainingMin === null) return "";
  if (state.remainingMin > 0) return ` <span class="muted">(${formatDurationKorean(state.remainingMin)} 남음)</span>`;
  if (state.remainingMin < 0) return ` <span class="muted">(${formatDurationKorean(-state.remainingMin)} 초과)</span>`;
  return ` <span class="muted">(퇴근 가능)</span>`;
}

function detailRow(state: MenuBarState): string {
  if (state.arrival === null) {
    return `<p class="today-detail muted">${escapeHtml(state.title)}</p>`;
  }
  const detail = `<p class="today-detail">출근 ${escapeHtml(state.arrival)} · 퇴근 ${escapeHtml(state.leaveAt ?? "-")}${remainingSuffix(state)}</p>`;
  if (state.coreNotice === null) return detail;
  const late = state.coreNotice.includes("지각") ? " core-notice-late" : "";
  return `${detail}<p class="core-notice${late}">${escapeHtml(state.coreNotice)}</p>`;
}

/** 월 과부족(분)을 "3시간 10분 부족" / "…초과" / "0분"으로 보여준다. */
function diffRowText(diffMin: number | null): string {
  if (diffMin === null) return "-";
  if (diffMin === 0) return "0분";
  const text = formatDurationKorean(Math.abs(diffMin));
  return diffMin < 0 ? `${text} 부족` : `${text} 초과`;
}

function dailyTargetText(state: MenuBarState): string {
  if (state.dailyTargetMin === null) return "-";
  if (state.dailyTargetMin <= 0) return "0분";
  return formatDurationKorean(state.dailyTargetMin);
}

function annualRow(annualRemaining: number | null): string {
  if (annualRemaining === null) return "";
  return `<div class="summary-row"><span class="label">잔여 연차</span><span class="value">${escapeHtml(formatDays(annualRemaining))}</span></div>`;
}

function summaryRows(state: MenuBarState, annualRemaining: number | null): string {
  return `<div class="summary-rows">
    <div class="summary-row"><span class="label">이번 달 (어제 기준)</span><span class="value">${escapeHtml(diffRowText(state.monthDiffMin))}</span></div>
    <div class="summary-row"><span class="label">지금 퇴근 시</span><span class="value">${escapeHtml(diffRowText(state.ifLeaveNowDiffMin))}</span></div>
    <div class="summary-row"><span class="label">하루 목표 (남은 ${state.remainingWorkDays ?? 0}일)</span><span class="value">${escapeHtml(dailyTargetText(state))}</span></div>
    ${annualRow(annualRemaining)}
  </div>`;
}

function recentDayDetail(day: RecentDay): string {
  switch (day.kind) {
    case "work":
      return `출근 ${day.inTime ?? "-"} · 퇴근 ${day.outTime ?? "-"} (${formatDurationKorean(day.minutes)} 근무)`;
    case "inProgress":
      return `출근 ${day.inTime ?? "-"} · 퇴근 전 (${formatDurationKorean(day.minutes)} 근무)`;
    case "leave":
      return "연차 등 휴가 (8시간 인정)";
    case "incomplete":
      return "출퇴근 기록 불완전";
    case "excluded":
      return "계산 제외";
    case "off":
      return "근무 기록 없음";
  }
}

function recentSubtitle(state: MenuBarState): string {
  if (state.recent.length === 0) return "";
  const target = state.recent.find((day) => day.date === activeRecentDate) ?? state.recent[state.recent.length - 1];
  return `${monthDayLabel(target.date)} (${target.weekday}) · ${recentDayDetail(target)}`;
}

/** 최근 14일 막대 그래프(SVG). 8시간 선은 점선, 오늘은 강조색, 기록 없는 날은 막대 대신 점으로
 * 보여준다. 매달 1일과 오늘(마지막 막대)에만 날짜 라벨을 붙인다. */
function recentChart(state: MenuBarState): string {
  const days = state.recent;
  if (days.length === 0) return "";
  const width = 324; // 팝오버 본문 안쪽 너비(360 − 좌우 패딩 18px × 2)
  const height = 96;
  const axisY = height - 14; // 아래쪽은 날짜 라벨 자리
  const barGap = 4;
  const barWidth = (width - barGap * (days.length - 1)) / days.length;
  const maxMinutes = Math.max(state.targetMin * 1.15, ...days.map((day) => day.minutes));
  const scale = (minutes: number) => (minutes <= 0 ? 0 : (minutes / maxMinutes) * (axisY - 6));
  const dashedY = axisY - scale(state.targetMin);
  const todayDate = days[days.length - 1].date;

  const bars = days
    .map((day, index) => {
      const x = index * (barWidth + barGap);
      const isToday = day.date === todayDate;
      if (day.minutes <= 0) {
        const cx = x + barWidth / 2;
        return `<circle class="recent-zero" data-date="${day.date}" cx="${cx.toFixed(1)}" cy="${(axisY - 1).toFixed(1)}" r="1.6"></circle>`;
      }
      const barHeight = Math.max(scale(day.minutes), 2);
      const y = axisY - barHeight;
      const classes = isToday ? "recent-bar today" : "recent-bar";
      return `<rect class="${classes}" data-date="${day.date}" x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barWidth.toFixed(1)}" height="${barHeight.toFixed(1)}" rx="2"></rect>`;
    })
    .join("");

  const labels = days
    .map((day, index) => {
      const isToday = day.date === todayDate;
      const isFirstOfMonth = day.date.endsWith("-01");
      if (!isToday && !isFirstOfMonth) return "";
      const x = index * (barWidth + barGap) + barWidth / 2;
      const text = isToday ? "오늘" : monthDayLabel(day.date);
      const classes = isToday ? "recent-label today" : "recent-label";
      return `<text class="${classes}" x="${x.toFixed(1)}" y="${height - 2}" text-anchor="middle">${escapeHtml(text)}</text>`;
    })
    .join("");

  return `<svg class="recent-chart" viewBox="0 0 ${width} ${height}" role="img" aria-label="최근 14일 근무시간">
    <line class="recent-dashed" x1="0" y1="${dashedY.toFixed(1)}" x2="${width}" y2="${dashedY.toFixed(1)}"></line>
    ${bars}${labels}
  </svg>`;
}

function recentSection(state: MenuBarState): string {
  return `<section class="recent-section">
    <button class="recent-header" id="recent-toggle" type="button" aria-expanded="${recentExpanded}">
      <span class="chevron" aria-hidden="true">⌄</span><span>최근 14일</span>
    </button>
    ${recentExpanded ? `<p class="recent-subtitle">${escapeHtml(recentSubtitle(state))}</p>${recentChart(state)}` : ""}
  </section>`;
}

function updateBanner(): string {
  if (!updateInfo) return "";
  return `<div class="update-banner">
    <span>v${escapeHtml(updateInfo.version)} 업데이트</span>
    <button class="primary-button" id="popover-install-update" type="button" ${installingUpdate ? "disabled" : ""}>${installingUpdate ? "설치 중…" : "업데이트"}</button>
  </div>`;
}

function dashboard(state: MenuBarState, annualRemaining: number | null): string {
  const workedText = state.workedMin === null ? "-" : formatDurationKorean(state.workedMin);
  const targetText = formatDurationKorean(state.targetMin);
  const percent = state.workedMin === null ? 0 : Math.max(0, Math.min(100, (state.workedMin / state.targetMin) * 100));
  return `${updateBanner()}
    <p class="eyebrow">오늘 근무</p>
    <div class="today-metric"><strong>${escapeHtml(workedText)}</strong><span>/ ${escapeHtml(targetText)}</span></div>
    <div class="progress-track"><div class="progress-fill" style="width: ${percent.toFixed(1)}%"></div></div>
    ${detailRow(state)}
    <hr class="divider" />
    ${summaryRows(state, annualRemaining)}
    ${recentSection(state)}`;
}

function popoverBody(): string {
  if (!snapshot) {
    return `<div class="popover-body"><div class="state-message"><p>불러오는 중…</p></div></div>`;
  }
  if (snapshot.loginRequired) {
    return `<div class="popover-body"><div class="state-message">
      <p>그룹웨어 로그인이 필요합니다.</p>
      <button class="primary-button" id="popover-login" type="button">그룹웨어 로그인</button>
    </div></div>`;
  }
  if (snapshot.state.needsRules || snapshot.error) {
    const message = snapshot.state.needsRules
      ? snapshot.state.error ?? "처음 보는 근태항목이 있습니다."
      : snapshot.error ?? "불러오는 데 실패했습니다.";
    return `<div class="popover-body"><div class="state-message">
      <p>${escapeHtml(message)}</p>
      <button class="primary-button" id="popover-open-main" type="button">앱 열기</button>
    </div></div>`;
  }
  return `<div class="popover-body">${dashboard(snapshot.state, snapshot.annualRemaining)}</div>`;
}

function footer(): string {
  return `<footer class="footer">
    <button class="icon-button" id="popover-refresh" type="button" aria-label="새로고침">↻</button>
    <span class="refresh-label" id="refresh-label">${escapeHtml(refreshedAgoText())}</span>
    <span class="spacer"></span>
    <button class="icon-button" id="popover-open" type="button" aria-label="앱 열기">↗</button>
    <button class="icon-button" id="popover-settings" type="button" aria-label="설정">⚙</button>
  </footer>`;
}

function settingsPanel(): string {
  if (!settingsOpen || !prefs) return "";
  return `<section class="settings-panel">
    ${actionError ? `<div class="error-banner">${escapeHtml(actionError)}</div>` : ""}
    <div class="settings-row">
      <label class="check"><input type="checkbox" id="pref-notify-before" ${prefs.notifyBefore ? "checked" : ""} /> 퇴근 N분 전 알림</label>
      <input type="number" id="pref-notify-before-min" min="1" max="120" value="${prefs.notifyBeforeMin}" />
    </div>
    <div class="settings-row"><label class="check"><input type="checkbox" id="pref-notify-leave" ${prefs.notifyLeave ? "checked" : ""} /> 퇴근 시각 알림</label></div>
    <div class="settings-row"><label class="check"><input type="checkbox" id="pref-notify-month" ${prefs.notifyMonth ? "checked" : ""} /> 월 부족분 메우는 시각 알림</label></div>
    <div class="settings-row"><label class="check"><input type="checkbox" id="pref-launch-at-login" ${prefs.launchAtLogin ? "checked" : ""} /> 로그인 시 자동 실행</label></div>
    <div class="settings-actions">
      <button class="secondary-button" id="settings-check-update" type="button" ${checkingUpdate ? "disabled" : ""}>${checkingUpdate ? "확인 중…" : "업데이트 확인"}</button>
      <button class="secondary-button" id="settings-quit" type="button">종료</button>
    </div>
  </section>`;
}

function render(): void {
  app.innerHTML = `<div class="popover">${popoverBody()}${snapshot ? footer() : ""}${settingsPanel()}</div>`;
  bindControls();
}

async function openLogin(): Promise<void> {
  try {
    await invoke<boolean>("open_login");
  } catch (error) {
    actionError = errorText(error);
    render();
  }
}

async function openMain(): Promise<void> {
  try {
    await invoke("open_main_window");
  } catch (error) {
    actionError = errorText(error);
    render();
  }
}

async function refresh(): Promise<void> {
  try {
    snapshot = await invoke<MenuBarSnapshot>("menubar_refresh");
    render();
  } catch (error) {
    actionError = errorText(error);
    render();
  }
}

async function checkForUpdate(): Promise<void> {
  checkingUpdate = true;
  render();
  try {
    const info = await invoke<UpdateInfo | null>("check_update");
    if (info) updateInfo = info;
  } catch (error) {
    actionError = errorText(error);
  } finally {
    checkingUpdate = false;
    render();
  }
}

function toggleSettings(): void {
  settingsOpen = !settingsOpen;
  actionError = "";
  render();
  if (settingsOpen) void checkForUpdate();
}

async function installUpdate(): Promise<void> {
  installingUpdate = true;
  render();
  try {
    await invoke("install_update");
    // 설치에 성공하면 앱이 재시작되므로 보통 여기까지 오지 않는다.
  } catch (error) {
    actionError = errorText(error);
    installingUpdate = false;
    render();
  }
}

async function updatePrefs(patch: Partial<AppPrefs>): Promise<void> {
  if (!prefs) return;
  prefs = { ...prefs, ...patch };
  render();
  try {
    await invoke("set_prefs", { prefs });
  } catch (error) {
    actionError = errorText(error);
    render();
  }
}

function bindControls(): void {
  document.querySelector("#popover-login")?.addEventListener("click", () => void openLogin());
  document.querySelector("#popover-open-main")?.addEventListener("click", () => void openMain());
  document.querySelector("#popover-open")?.addEventListener("click", () => void openMain());
  document.querySelector("#popover-refresh")?.addEventListener("click", () => void refresh());
  document.querySelector("#popover-settings")?.addEventListener("click", toggleSettings);
  document.querySelector("#popover-install-update")?.addEventListener("click", () => void installUpdate());
  document.querySelector("#recent-toggle")?.addEventListener("click", () => {
    recentExpanded = !recentExpanded;
    render();
  });
  document.querySelectorAll<SVGElement>("[data-date]").forEach((element) => {
    const date = element.dataset.date;
    if (!date) return;
    element.addEventListener("mouseenter", () => {
      activeRecentDate = date;
      render();
    });
    element.addEventListener("click", () => {
      activeRecentDate = date;
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#pref-notify-before")?.addEventListener("change", (event) => {
    void updatePrefs({ notifyBefore: (event.target as HTMLInputElement).checked });
  });
  document.querySelector<HTMLInputElement>("#pref-notify-before-min")?.addEventListener("change", (event) => {
    const value = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(value) && value > 0) void updatePrefs({ notifyBeforeMin: Math.round(value) });
  });
  document.querySelector<HTMLInputElement>("#pref-notify-leave")?.addEventListener("change", (event) => {
    void updatePrefs({ notifyLeave: (event.target as HTMLInputElement).checked });
  });
  document.querySelector<HTMLInputElement>("#pref-notify-month")?.addEventListener("change", (event) => {
    void updatePrefs({ notifyMonth: (event.target as HTMLInputElement).checked });
  });
  document.querySelector<HTMLInputElement>("#pref-launch-at-login")?.addEventListener("change", (event) => {
    void updatePrefs({ launchAtLogin: (event.target as HTMLInputElement).checked });
  });
  document.querySelector("#settings-check-update")?.addEventListener("click", () => void checkForUpdate());
  document.querySelector("#settings-quit")?.addEventListener("click", () => void invoke("quit_app"));
}

async function loadInitial(): Promise<void> {
  try {
    snapshot = await invoke<MenuBarSnapshot>("menubar_state");
  } catch (error) {
    actionError = errorText(error);
  }
  try {
    prefs = await invoke<AppPrefs>("get_prefs");
  } catch {
    // 설정을 못 읽어도 대시보드는 보여준다. ⚙를 열 때 다시 시도할 수 있다.
  }
  render();
}

render();
void loadInitial();

void listen<MenuBarSnapshot>("menubar://state", (event) => {
  snapshot = event.payload;
  render();
});

void listen<UpdateInfo>("updater://available", (event) => {
  updateInfo = event.payload;
  render();
});

window.addEventListener("focus", () => {
  invoke<MenuBarSnapshot>("menubar_state")
    .then((value) => {
      snapshot = value;
      render();
    })
    .catch(() => {});
});

window.setInterval(() => {
  const label = document.querySelector<HTMLElement>("#refresh-label");
  if (label) label.textContent = refreshedAgoText();
}, 1000);
