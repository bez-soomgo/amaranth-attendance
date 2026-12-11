export type ItemRule =
  | "general"
  | "bonus4h"
  | "leave8h"
  | "deduct_requested"
  | "exclude";

export type DayKind = "work" | "leave" | "inProgress" | "incomplete" | "excluded";

export interface DayRow {
  date: string;
  weekday: string;
  item: string;
  kind: DayKind;
  actualIn: string | null;
  recognizedIn: string | null;
  out: string | null;
  workedMin: number | null;
  breakMin: number;
  bonusMin: number;
  finalMin: number | null;
  note: string;
}

export interface Summary {
  workDays: number;
  actualDays: number;
  leaveDays: number;
  targetMin: number;
  totalMin: number;
  diffMin: number;
}

export interface Report {
  period: string;
  rows: DayRow[];
  summary: Summary;
  notes: string[];
  inProgressArrival: string | null;
  inProgressBonus: boolean;
}

export type Analysis =
  | { status: "needsRules"; unknownItems: string[] }
  | { status: "ready"; report: Report };

export interface TodayPlan {
  neededMin: number;
  workNeededMin: number;
  recognizedIn: string;
  leaveAt: string | null;
  breakApplied: boolean;
  alreadyMet: boolean;
  halfDayNotice: boolean;
}

// --- 메뉴 바·팝오버 (attendance::menubar / top-level menubar) ---

export type RecentKind = "work" | "leave" | "inProgress" | "incomplete" | "excluded" | "off";

export interface RecentDay {
  date: string;
  weekday: string;
  minutes: number;
  kind: RecentKind;
  inTime: string | null;
  outTime: string | null;
}

export interface MenuBarState {
  title: string;
  arrival: string | null;
  workedMin: number | null;
  targetMin: number;
  leaveAt: string | null;
  remainingMin: number | null;
  monthDiffMin: number | null;
  ifLeaveNowDiffMin: number | null;
  remainingWorkDays: number | null;
  dailyTargetMin: number | null;
  monthLeaveAt: string | null;
  recent: RecentDay[];
  needsRules: boolean;
  error: string | null;
}

export interface MenuBarSnapshot {
  title: string;
  state: MenuBarState;
  lastFetchedAt: string | null;
  loginRequired: boolean;
  error: string | null;
}

export interface SentNotification {
  date: string;
  kind: string;
}

export interface AppPrefs {
  notifyBefore: boolean;
  notifyBeforeMin: number;
  notifyLeave: boolean;
  notifyMonth: boolean;
  launchAtLogin: boolean;
  sentNotifications: SentNotification[];
  notificationIntroSent: boolean;
}

export interface UpdateInfo {
  version: string;
  notes: string | null;
}
