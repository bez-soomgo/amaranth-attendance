//! 메뉴 바에 띄울 상태를 계산하는 순수 함수 모음. I/O는 하지 않는다(조회는 `groupware`, 저장은
//! `menubar`(백그라운드 갱신기, 추후 추가)의 몫). `build_state`가 그룹웨어에서 받은 원시 행과
//! "지금"(날짜 + 분)을 받아 `MenuBarState`를 만들고, `due_notifications`가 그 상태를 보고 지금
//! 보낼 알림을 고른다.

use crate::attendance::{
    calc::analyze,
    model::{Analysis, DayKind, DayRow, ItemRule, RawRow, Report},
    rules::{norm, resolve},
    time::{fmt_clock, parse_hm, CORE_END_MIN},
    today::plan_today,
};
use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 하루 기준 근무 목표(분) = 8시간. `calc.rs`의 `target_min` 산식(근무일수 × 480)과 같은 상수다.
const TARGET_MIN: i32 = 480;
/// 14:00. `calc.rs`의 휴게 판정 기준(`out_min > 840`)과 같다.
const BREAK_START_MIN: i32 = 840;
/// 14:00 이후 퇴근이면 차감하는 점심 휴게.
const BREAK_MIN: i32 = 60;
/// 오전/오후반차 등 4시간 가산 항목의 보너스 분.
const BONUS_MIN: i32 = 240;

/// 최근 14일 막대에 쓰는 하루 분류. `model::DayKind`와 거의 같지만 데이터가 없는 날을 위한
/// `Off`가 추가된다(주말·공휴일, 또는 아직 출근하지 않은 오늘).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RecentKind {
    Work,
    Leave,
    InProgress,
    Incomplete,
    Excluded,
    Off,
}

/// 최근 14일 막대의 하루치 데이터.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentDay {
    pub date: String,
    pub weekday: String,
    pub minutes: i32,
    pub kind: RecentKind,
    pub in_time: Option<String>,
    pub out_time: Option<String>,
}

/// 메뉴 바 제목·팝오버에 필요한 모든 값. 전부 계산된 값이며, 그룹웨어 응답은 호출부에서
/// `RawRow`로 미리 바꿔 넣는다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MenuBarState {
    /// 메뉴 바 텍스트: "45분 남음" / "1시간 5분 남음" / "퇴근 가능 +12분" / "출근 전" / "휴무".
    pub title: String,
    pub arrival: Option<String>,
    /// 오늘 실시간 근무 분. 출근 전이면 `None`.
    pub worked_min: Option<i32>,
    /// 하루 목표(분). 항상 480.
    pub target_min: i32,
    /// 오늘의 8시간 선(퇴근 가능 시각). 출근 전이면 `None`.
    pub leave_at: Option<String>,
    /// `leave_at` − now. 지난 뒤에는 음수.
    pub remaining_min: Option<i32>,
    /// 이번 달(오늘 제외) 과부족. `analyze().summary.diff_min`.
    pub month_diff_min: Option<i32>,
    /// 지금 바로 퇴근하면 이번 달 과부족이 얼마가 되는지. 오늘 출근했을 때만 값이 있다.
    pub if_leave_now_diff_min: Option<i32>,
    /// 오늘을 포함해 이번 달 남은 "정상근무 & 휴가 아님" 일수.
    pub remaining_work_days: Option<u32>,
    /// 남은 일수로 월 과부족을 나누어 하루에 채워야 하는 목표(분).
    pub daily_target_min: Option<i32>,
    /// 월 부족분을 다 채우는 퇴근 시각(`today::plan_today`).
    pub month_leave_at: Option<String>,
    /// `month_leave_at` 이 월 부족분이 아니라 코어 근무 종료(16:00) 하한 때문에 정해졌으면 true.
    pub month_core_hold: bool,
    /// 코어 근무(11–16시) 안내 한 줄. 지각 / 16:00까지 근무 / 없음.
    pub core_notice: Option<String>,
    /// 오늘을 포함해 최근 14일(달력 기준).
    pub recent: Vec<RecentDay>,
    /// 미지정 근태 항목이 있어 계산할 수 없을 때 true. 이때 다른 필드는 모두 비어 있다.
    pub needs_rules: bool,
    pub error: Option<String>,
}

/// 알림 종류. `prefs`에 보낸 기록을 저장할 때도 이 값을 그대로 쓴다.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotifyKind {
    /// 퇴근 N분 전.
    Before,
    /// 퇴근 시각(오늘 8시간 채움) 정각.
    Leave,
    /// 월 부족분을 다 채우는 시각.
    Month,
}

fn weekday_kr(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => "월",
        Weekday::Tue => "화",
        Weekday::Wed => "수",
        Weekday::Thu => "목",
        Weekday::Fri => "금",
        Weekday::Sat => "토",
        Weekday::Sun => "일",
    }
}

/// `calc.rs`의 "인정출근" 규칙: 08:00 이전 출근은 08:00으로 올림.
fn recognized_arrival(arrival_min: i32) -> i32 {
    arrival_min.max(TARGET_MIN)
}

/// 아직 퇴근하지 않은 오늘의 "지금까지 일한 시간".
///
/// `calc.rs`와 같은 규칙: 지금(`now_min`)이 14:00을 넘으면 점심 휴게 60분을 차감한다 —
/// `leave_at_min`이 같은 기준으로 8시간 선을 60분 뒤로 미는 것과 짝이 맞아야, 일하는 동안
/// 항상 `workedMin + remainingMin == 480`(또는 보너스 포함 시 그만큼 더)이 성립한다. 예:
/// 출근 10:55 · 지금 18:00 → 경과 425분 − 휴게 60분 = 365분(퇴근선 19:55, 남은 115분,
/// 365+115=480).
fn live_worked_min(recognized_min: i32, now_min: i32, bonus: bool) -> i32 {
    let elapsed = (now_min - recognized_min).max(0);
    let break_min = if now_min > BREAK_START_MIN { BREAK_MIN } else { 0 };
    let bonus_credit = if bonus { BONUS_MIN } else { 0 };
    (elapsed - break_min).max(0) + bonus_credit
}

/// 오늘의 8시간 선(퇴근 가능 시각, 분). 반가산 항목이면 실제로 채워야 할 시간이 4시간뿐이므로
/// 그만큼 당겨진다. 휴게는 `calc.rs`와 같이 "이 시각이 14:00을 넘으면 60분 차감"이 아니라
/// "60분을 더 채워야 하므로 선이 60분 뒤로 밀린다"로 반영한다(같은 규칙, 반대 방향 적용).
fn leave_at_min(recognized_min: i32, bonus: bool) -> i32 {
    let needed = TARGET_MIN - if bonus { BONUS_MIN } else { 0 };
    let leave = recognized_min + needed;
    if leave > BREAK_START_MIN {
        leave + BREAK_MIN
    } else {
        leave
    }
}

fn format_duration_kr(minutes: i32) -> String {
    let hours = minutes / 60;
    let rest = minutes % 60;
    if hours <= 0 {
        format!("{rest}분")
    } else if rest == 0 {
        format!("{hours}시간")
    } else {
        format!("{hours}시간 {rest}분")
    }
}

fn build_title(arrival: Option<i32>, non_work_day: bool, leave_at_minutes: Option<i32>, now_min: i32) -> String {
    let Some(_) = arrival else {
        return if non_work_day { "휴무".to_owned() } else { "출근 전".to_owned() };
    };
    let leave_at = leave_at_minutes.expect("출근했으면 퇴근 가능 시각도 계산된다");
    let remaining = leave_at - now_min;
    if remaining > 0 {
        format!("{} 남음", format_duration_kr(remaining))
    } else if remaining < 0 {
        format!("퇴근 가능 +{}", format_duration_kr(-remaining))
    } else {
        "퇴근 가능".to_owned()
    }
}

/// 오늘을 포함해, 이번 달 남은 날 중 "정상근무"이고 휴가(8시간 인정)·계산 제외가 아닌 날 수.
/// 미지정 근태 항목(`resolve`가 `None`)은 배제하지 않는다 — 아직 근태를 신청하지 않은 미래
/// 근무일은 보통 항목이 빈 문자열(일반 근무)이고, `analyze()`는 미래 행을 아예 보지 않으므로
/// 여기서 막지 않으면 "미지정이라 패닉"이 날 자리가 없다.
fn remaining_work_days(rows: &[RawRow], custom: &BTreeMap<String, ItemRule>, today: NaiveDate) -> u32 {
    rows.iter()
        .filter(|row| {
            row.date >= today
                && row.status == "정상근무"
                && !matches!(
                    resolve(&norm(&row.item), custom),
                    Some(ItemRule::Leave8h) | Some(ItemRule::Exclude)
                )
        })
        .count() as u32
}

/// 남은 일수로 이번 달 과부족(`diff_min`)을 나누어 하루에 채워야 할 목표(분). 부족한 쪽이든
/// 남는 쪽이든 N일 동안 정확히 맞추도록 올림(ceil) 처리한다(부족분을 못 채우는 쪽으로 반올림
/// 되지 않도록).
fn daily_target_min(diff_min: i32, remaining_days: u32) -> Option<i32> {
    if remaining_days == 0 {
        return None;
    }
    let days = f64::from(remaining_days);
    let total_needed = f64::from(TARGET_MIN) * days - f64::from(diff_min);
    Some((total_needed / days).ceil() as i32)
}

/// 오늘 데이터가 그룹웨어의 "정상근무 아님"(휴일 등) 행으로 와 있으면 그걸 따르고, 없으면
/// 주말 여부로 판단한다(공휴일인데 행 자체가 없는 경우는 "출근 전"으로 보인다 — 실데이터로
/// 미확인).
fn is_non_work_day(rows_this: &[RawRow], today: NaiveDate) -> bool {
    match rows_this.iter().find(|row| row.date == today) {
        Some(row) => row.status != "정상근무",
        None => matches!(today.weekday(), Weekday::Sat | Weekday::Sun),
    }
}

fn recent_kind(kind: &DayKind) -> RecentKind {
    match kind {
        DayKind::Work => RecentKind::Work,
        DayKind::Leave => RecentKind::Leave,
        DayKind::InProgress => RecentKind::InProgress,
        DayKind::Incomplete => RecentKind::Incomplete,
        DayKind::Excluded => RecentKind::Excluded,
    }
}

fn day_from_report(rows: &[DayRow], date: NaiveDate) -> RecentDay {
    let date_text = date.format("%Y-%m-%d").to_string();
    match rows.iter().find(|row| row.date == date_text) {
        Some(row) => RecentDay {
            date: date_text,
            weekday: row.weekday.clone(),
            minutes: row.final_min.unwrap_or(0),
            kind: recent_kind(&row.kind),
            in_time: row.actual_in.clone(),
            out_time: row.out.clone(),
        },
        None => RecentDay {
            date: date_text,
            weekday: weekday_kr(date).to_owned(),
            minutes: 0,
            kind: RecentKind::Off,
            in_time: None,
            out_time: None,
        },
    }
}

/// 오늘은 `report.rows`(완료된 날 기준)가 아니라 실시간 값을 쓴다.
fn today_recent_day(today: NaiveDate, now_min: i32, arrival: Option<i32>, bonus: bool) -> RecentDay {
    let date_text = today.format("%Y-%m-%d").to_string();
    let weekday = weekday_kr(today).to_owned();
    match arrival {
        Some(arrival_min) => {
            let recognized = recognized_arrival(arrival_min);
            RecentDay {
                date: date_text,
                weekday,
                minutes: live_worked_min(recognized, now_min, bonus),
                kind: RecentKind::InProgress,
                in_time: Some(fmt_clock(arrival_min)),
                out_time: None,
            }
        }
        None => RecentDay {
            date: date_text,
            weekday,
            minutes: 0,
            kind: RecentKind::Off,
            in_time: None,
            out_time: None,
        },
    }
}

fn build_recent(
    report_this: &Report,
    report_prev: &Report,
    today: NaiveDate,
    now_min: i32,
    arrival: Option<i32>,
    bonus: bool,
) -> Vec<RecentDay> {
    (0..14u64)
        .map(|offset| today - Days::new(13 - offset))
        .map(|date| {
            if date == today {
                today_recent_day(today, now_min, arrival, bonus)
            } else if date.year() == today.year() && date.month() == today.month() {
                day_from_report(&report_this.rows, date)
            } else {
                day_from_report(&report_prev.rows, date)
            }
        })
        .collect()
}

fn needs_rules_state(unknown_items: Vec<String>) -> MenuBarState {
    MenuBarState {
        title: "근태 규칙 필요".to_owned(),
        arrival: None,
        worked_min: None,
        target_min: TARGET_MIN,
        leave_at: None,
        remaining_min: None,
        month_diff_min: None,
        if_leave_now_diff_min: None,
        remaining_work_days: None,
        daily_target_min: None,
        month_leave_at: None,
        month_core_hold: false,
        core_notice: None,
        recent: Vec::new(),
        needs_rules: true,
        error: Some(format!("미지정 근태 항목: {}", unknown_items.join(", "))),
    }
}

/// 이번 달·지난달 원시 행과 "지금"으로 메뉴 바 상태를 계산한다. 순수 함수(I/O 없음) — 조회는
/// 호출부(`groupware`)가, 결과를 트레이·팝오버에 반영하는 건 백그라운드 갱신기가 맡는다.
///
/// - `rows_this`: 이번 달 원시 행(이번 달 1일 ~ 말일, 휴일 포함 조회 결과).
/// - `rows_prev`: 지난달 원시 행. 최근 14일이 달 경계를 넘지 않으면 빈 슬라이스도 된다.
/// - `arrival`/`bonus`: 오늘 출근 시각(분)과 오늘 항목이 4시간 가산 대상인지. 그룹웨어가 아직
///   오늘 행을 안 줄 수 있어 호출부가 별도로 읽어(`lib.rs`의 `in_progress_arrival` 흐름과 동일)
///   넘긴다.
pub fn build_state(
    rows_this: &[RawRow],
    rows_prev: &[RawRow],
    custom: &BTreeMap<String, ItemRule>,
    today: NaiveDate,
    now_min: i32,
    arrival: Option<i32>,
    bonus: bool,
) -> MenuBarState {
    let analysis_this = analyze(rows_this, custom, today);
    let prev_today = today
        .with_day(1)
        .and_then(|first| first.pred_opt())
        .unwrap_or(today);
    let analysis_prev = analyze(rows_prev, custom, prev_today);

    let unknown_this = match &analysis_this {
        Analysis::NeedsRules { unknown_items } => Some(unknown_items.clone()),
        Analysis::Ready { .. } => None,
    };
    let unknown_prev = match &analysis_prev {
        Analysis::NeedsRules { unknown_items } => Some(unknown_items.clone()),
        Analysis::Ready { .. } => None,
    };
    if unknown_this.is_some() || unknown_prev.is_some() {
        let mut items = unknown_this.unwrap_or_default();
        for item in unknown_prev.unwrap_or_default() {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        return needs_rules_state(items);
    }
    let report_this = match analysis_this {
        Analysis::Ready { report } => report,
        Analysis::NeedsRules { .. } => unreachable!("위에서 이미 걸러짐"),
    };
    let report_prev = match analysis_prev {
        Analysis::Ready { report } => report,
        Analysis::NeedsRules { .. } => unreachable!("위에서 이미 걸러짐"),
    };

    let non_work_day = is_non_work_day(rows_this, today);
    let recognized = arrival.map(recognized_arrival);
    let worked_min = recognized.map(|recognized_min| live_worked_min(recognized_min, now_min, bonus));
    let leave_at_minutes = recognized.map(|recognized_min| leave_at_min(recognized_min, bonus));
    let leave_at = leave_at_minutes.map(fmt_clock);
    let remaining_min = leave_at_minutes.map(|leave| leave - now_min);
    let title = build_title(arrival, non_work_day, leave_at_minutes, now_min);

    let month_diff_min = report_this.summary.diff_min;
    let if_leave_now_diff_min = worked_min.map(|worked| month_diff_min + worked - TARGET_MIN);

    let remaining_days = remaining_work_days(rows_this, custom, today);
    let daily_target = daily_target_min(month_diff_min, remaining_days);

    let month_plan = arrival.map(|arrival_min| plan_today(&report_this.summary, arrival_min, bonus));
    let month_leave_at = month_plan.as_ref().and_then(|plan| plan.leave_at.clone());
    let month_core_hold = month_plan.as_ref().is_some_and(|plan| plan.core_hold);
    let core_notice = match (&month_plan, arrival) {
        (Some(plan), Some(_)) if plan.core_late => Some("11:00 이후 출근 — 코어 근무 지각".to_owned()),
        (Some(plan), Some(_)) if !bonus && plan.already_met && now_min < CORE_END_MIN => {
            Some("16:00까지 코어 근무".to_owned())
        }
        _ => None,
    };

    let recent = build_recent(&report_this, &report_prev, today, now_min, arrival, bonus);

    MenuBarState {
        title,
        arrival: arrival.map(fmt_clock),
        worked_min,
        target_min: TARGET_MIN,
        leave_at,
        remaining_min,
        month_diff_min: Some(month_diff_min),
        if_leave_now_diff_min,
        remaining_work_days: Some(remaining_days),
        daily_target_min: daily_target,
        month_leave_at,
        month_core_hold,
        core_notice,
        recent,
        needs_rules: false,
        error: None,
    }
}

fn is_due(scheduled_min: i32, now_min: i32) -> bool {
    now_min >= scheduled_min && now_min - scheduled_min <= 30
}

/// `state`와 "지금"을 보고 지금 보낼 알림을 고른다. 이미 지난 기준 시각(퇴근 N분 전·퇴근·월
/// 부족분 메움)마다, 지났고(≥) 30분 이내이며 아직 안 보낸 것만 돌려준다 — 앱이 한참 뒤에
/// 켜졌을 때 지난 알림을 한꺼번에 쏟아내지 않기 위해서다.
pub fn due_notifications(
    state: &MenuBarState,
    now_min: i32,
    before_min: i32,
    enabled: [bool; 3],
    already_sent: &[NotifyKind],
) -> Vec<(NotifyKind, String)> {
    let mut notifications = Vec::new();
    let already = |kind: NotifyKind| already_sent.contains(&kind);

    if enabled[0] && !already(NotifyKind::Before) {
        if let Some(leave_min) = state.leave_at.as_deref().and_then(parse_hm) {
            let scheduled = leave_min - before_min;
            if is_due(scheduled, now_min) {
                notifications.push((
                    NotifyKind::Before,
                    format!("{before_min}분 뒤 퇴근 ({})", fmt_clock(leave_min)),
                ));
            }
        }
    }
    if enabled[1] && !already(NotifyKind::Leave) {
        if let Some(leave_min) = state.leave_at.as_deref().and_then(parse_hm) {
            if is_due(leave_min, now_min) {
                notifications.push((NotifyKind::Leave, "퇴근 시간입니다 — 오늘 8시간을 채웠어요".to_owned()));
            }
        }
    }
    if enabled[2] && !already(NotifyKind::Month) {
        if let Some(month_min) = state.month_leave_at.as_deref().and_then(parse_hm) {
            if is_due(month_min, now_min) {
                let message = if state.month_core_hold {
                    "코어 근무 종료(16:00) — 이번 달 부족분은 이미 채웠어요".to_owned()
                } else {
                    format!("이번 달 부족분을 다 채웠어요 ({})", fmt_clock(month_min))
                };
                notifications.push((NotifyKind::Month, message));
            }
        }
    }
    notifications
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attendance::model::ItemRule;

    fn raw(date: NaiveDate, status: &str, item: &str, actual_in: Option<i32>, actual_out: Option<i32>) -> RawRow {
        RawRow {
            date,
            weekday: weekday_kr(date).to_owned(),
            status: status.to_owned(),
            item: item.to_owned(),
            req_start: None,
            req_end: None,
            outing_min: None,
            actual_in,
            actual_out,
        }
    }

    fn sample_state() -> MenuBarState {
        MenuBarState {
            title: String::new(),
            arrival: Some("10:55".to_owned()),
            worked_min: Some(425),
            target_min: TARGET_MIN,
            leave_at: Some("19:55".to_owned()),
            remaining_min: Some(115),
            month_diff_min: Some(0),
            if_leave_now_diff_min: Some(0),
            remaining_work_days: Some(1),
            daily_target_min: Some(480),
            month_leave_at: Some("19:30".to_owned()),
            month_core_hold: false,
            core_notice: None,
            recent: Vec::new(),
            needs_rules: false,
            error: None,
        }
    }

    #[test]
    fn arrival_10_55_now_18_00_deducts_the_lunch_break_from_worked_time() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let state = build_state(&[], &[], &BTreeMap::new(), today, 18 * 60, Some(10 * 60 + 55), false);
        assert_eq!(state.worked_min, Some(365));
        assert_eq!(state.leave_at.as_deref(), Some("19:55"));
        assert_eq!(state.remaining_min, Some(115));
        assert_eq!(state.title, "1시간 55분 남음");
        // 일하는 동안은 worked + remaining == 480(목표)이 항상 성립해야 한다.
        assert_eq!(state.worked_min.unwrap() + state.remaining_min.unwrap(), 480);
    }

    #[test]
    fn arrival_10_55_now_19_10_matches_the_reference_screenshot() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let state = build_state(&[], &[], &BTreeMap::new(), today, 19 * 60 + 10, Some(10 * 60 + 55), false);
        assert_eq!(state.worked_min, Some(435));
        assert_eq!(state.leave_at.as_deref(), Some("19:55"));
        assert_eq!(state.remaining_min, Some(45));
        assert_eq!(state.title, "45분 남음");
        assert_eq!(state.worked_min.unwrap() + state.remaining_min.unwrap(), 480);
    }

    #[test]
    fn arrival_before_eight_am_floors_to_eight() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let state = build_state(&[], &[], &BTreeMap::new(), today, 500, Some(7 * 60 + 30), false);
        assert_eq!(state.arrival.as_deref(), Some("07:30"));
        // 인정출근 08:00부터 계산하므로 09:20(=500분)까지 경과는 20분.
        assert_eq!(state.worked_min, Some(20));
    }

    #[test]
    fn worked_min_is_plain_elapsed_time_before_two_pm() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let state = build_state(&[], &[], &BTreeMap::new(), today, 700, Some(480), false);
        assert_eq!(state.worked_min, Some(220));
    }

    #[test]
    fn title_shows_overtime_after_leave_at_has_passed() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        // leave_at = 655.max(480)+480=1135 > 840 → +60 = 1195(19:55). now=1300 → 105분 초과.
        let state = build_state(&[], &[], &BTreeMap::new(), today, 1300, Some(655), false);
        assert_eq!(state.title, "퇴근 가능 +1시간 45분");
    }

    #[test]
    fn title_is_before_work_or_off_depending_on_day_type_when_not_arrived() {
        let weekday = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(weekday.weekday(), Weekday::Thu);
        let state = build_state(&[], &[], &BTreeMap::new(), weekday, 600, None, false);
        assert_eq!(state.title, "출근 전");

        let mut saturday = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        while saturday.weekday() != Weekday::Sat {
            saturday = saturday.succ_opt().unwrap();
        }
        let off_state = build_state(&[], &[], &BTreeMap::new(), saturday, 600, None, false);
        assert_eq!(off_state.title, "휴무");
    }

    #[test]
    fn remaining_work_days_counts_only_future_normal_non_leave_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let rows = [
            raw(today.pred_opt().unwrap(), "정상근무", "", Some(480), Some(1020)), // 과거 — 제외
            raw(today, "정상근무", "", Some(480), None),                           // 오늘 포함
            raw(today.succ_opt().unwrap(), "정상근무", "", None, None),            // 미래 근무일
            raw(
                today.succ_opt().unwrap().succ_opt().unwrap(),
                "정상근무",
                "연차",
                None,
                None,
            ), // 휴가 — 제외
            raw(
                today.succ_opt().unwrap().succ_opt().unwrap().succ_opt().unwrap(),
                "휴일",
                "",
                None,
                None,
            ), // 휴일 — 제외
        ];
        assert_eq!(remaining_work_days(&rows, &BTreeMap::new(), today), 2);
    }

    #[test]
    fn daily_target_min_rounds_up_so_the_shortfall_is_fully_covered() {
        assert_eq!(daily_target_min(-90, 3), Some(510));
        assert_eq!(daily_target_min(-100, 3), Some(514));
        assert_eq!(daily_target_min(100, 4), Some(455));
        assert_eq!(daily_target_min(0, 0), None);
    }

    #[test]
    fn recent_merges_fourteen_days_across_month_boundary() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let rows_this = [
            raw(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), "정상근무", "", Some(480), Some(1020)),
            raw(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), "정상근무", "", Some(480), Some(1020)),
        ];
        let rows_prev = [raw(
            NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            "정상근무",
            "",
            Some(480),
            Some(1020),
        )];
        let state = build_state(&rows_this, &rows_prev, &BTreeMap::new(), today, 600, Some(480), false);
        assert_eq!(state.recent.len(), 14);
        assert_eq!(state.recent[0].date, "2026-11-20");
        assert_eq!(state.recent[0].kind, RecentKind::Work);
        assert_eq!(state.recent[0].minutes, 480);
        assert_eq!(state.recent.last().unwrap().date, "2026-12-03");
        assert_eq!(state.recent.last().unwrap().kind, RecentKind::InProgress);

        let dec1 = state.recent.iter().find(|day| day.date == "2026-12-01").unwrap();
        assert_eq!(dec1.kind, RecentKind::Work);

        let empty_day = state.recent.iter().find(|day| day.date == "2026-11-25").unwrap();
        assert_eq!(empty_day.kind, RecentKind::Off);
        assert_eq!(empty_day.minutes, 0);
    }

    #[test]
    fn unresolved_item_returns_needs_rules_state_instead_of_panicking() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let rows = [raw(today, "정상근무", "재택근무", Some(480), Some(1020))];
        let state = build_state(&rows, &[], &BTreeMap::new(), today, 600, None, false);
        assert!(state.needs_rules);
        assert!(state.error.as_deref().unwrap_or("").contains("재택근무"));
        assert!(state.recent.is_empty());
        assert_eq!(state.worked_min, None);
    }

    #[test]
    fn unresolved_item_in_previous_month_also_surfaces_as_needs_rules() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let custom = BTreeMap::from([("재택근무".to_owned(), ItemRule::Exclude)]);
        let rows_prev = [raw(
            NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            "정상근무",
            "출장",
            Some(480),
            Some(1020),
        )];
        let state = build_state(&[], &rows_prev, &custom, today, 600, None, false);
        assert!(state.needs_rules);
        assert!(state.error.as_deref().unwrap_or("").contains("출장"));
    }

    #[test]
    fn due_notifications_fires_the_before_notice_with_the_right_message() {
        let state = sample_state();
        // leave_at=19:55(1195), before_min=10 → scheduled=1185(19:45).
        let notes = due_notifications(&state, 1185, 10, [true, true, true], &[]);
        assert_eq!(notes.len(), 2); // before + month(19:30=1170, 1185-1170=15<=30 이므로 함께 울림)
        assert!(notes.iter().any(|(kind, message)| *kind == NotifyKind::Before
            && message == "10분 뒤 퇴근 (19:55)"));
    }

    #[test]
    fn due_notifications_fires_the_leave_notice_exactly_at_leave_at() {
        let state = sample_state();
        let notes = due_notifications(&state, 1195, 10, [false, true, false], &[]);
        assert_eq!(notes, vec![(NotifyKind::Leave, "퇴근 시간입니다 — 오늘 8시간을 채웠어요".to_owned())]);
    }

    #[test]
    fn due_notifications_fires_the_month_notice_with_its_time() {
        let state = sample_state();
        let notes = due_notifications(&state, 1170, 10, [false, false, true], &[]);
        assert_eq!(
            notes,
            vec![(NotifyKind::Month, "이번 달 부족분을 다 채웠어요 (19:30)".to_owned())]
        );
    }

    #[test]
    fn due_notifications_uses_core_text_when_month_time_is_the_core_floor() {
        let mut state = sample_state();
        state.month_leave_at = Some("16:00".to_owned());
        state.month_core_hold = true;
        let notes = due_notifications(&state, CORE_END_MIN, 10, [false, false, true], &[]);
        assert_eq!(
            notes,
            vec![(
                NotifyKind::Month,
                "코어 근무 종료(16:00) — 이번 달 부족분은 이미 채웠어요".to_owned()
            )]
        );
    }

    fn met_rows(today: NaiveDate) -> Vec<RawRow> {
        // 이번 달 과거 근무일 이틀(각 08:00~21:00, 휴게 후 12시간) → 월 목표를 이미 채움.
        let day1 = today.pred_opt().unwrap();
        let day2 = day1.pred_opt().unwrap();
        vec![
            raw(day1, "정상근무", "", Some(480), Some(1260)),
            raw(day2, "정상근무", "", Some(480), Some(1260)),
        ]
    }

    #[test]
    fn month_leave_at_is_floored_to_core_end_and_notice_when_target_is_met() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let rows = met_rows(today);
        let state = build_state(&rows, &[], &BTreeMap::new(), today, 12 * 60, Some(9 * 60), false);
        assert_eq!(state.month_leave_at.as_deref(), Some("16:00"));
        assert!(state.month_core_hold);
        assert_eq!(state.core_notice.as_deref(), Some("16:00까지 코어 근무"));
        // 8시간 선은 그대로.
        assert_eq!(state.leave_at.as_deref(), Some("18:00"));

        let after = build_state(&rows, &[], &BTreeMap::new(), today, 16 * 60 + 5, Some(9 * 60), false);
        assert_eq!(after.core_notice, None);

        let bonus = build_state(&rows, &[], &BTreeMap::new(), today, 12 * 60, Some(9 * 60), true);
        assert_eq!(bonus.month_leave_at, None);
        assert!(!bonus.month_core_hold);
        assert_eq!(bonus.core_notice, None);
    }

    #[test]
    fn core_notice_flags_late_arrival_only_on_general_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let late = build_state(&[], &[], &BTreeMap::new(), today, 12 * 60, Some(11 * 60 + 30), false);
        assert_eq!(late.core_notice.as_deref(), Some("11:00 이후 출근 — 코어 근무 지각"));
        let late_bonus = build_state(&[], &[], &BTreeMap::new(), today, 12 * 60, Some(11 * 60 + 30), true);
        assert_eq!(late_bonus.core_notice, None);
        let before = build_state(&[], &[], &BTreeMap::new(), today, 600, None, false);
        assert_eq!(before.core_notice, None);
        let on_time = build_state(&[], &[], &BTreeMap::new(), today, 12 * 60, Some(11 * 60), false);
        assert_eq!(on_time.core_notice, None);
    }

    #[test]
    fn due_notifications_skips_when_already_sent() {
        let state = sample_state();
        let notes = due_notifications(&state, 1195, 10, [false, true, false], &[NotifyKind::Leave]);
        assert!(notes.is_empty());
    }

    #[test]
    fn due_notifications_skips_when_more_than_thirty_minutes_late() {
        let state = sample_state();
        let notes = due_notifications(&state, 1195 + 31, 10, [false, true, false], &[]);
        assert!(notes.is_empty());
    }

    #[test]
    fn due_notifications_skips_when_disabled() {
        let state = sample_state();
        let notes = due_notifications(&state, 1195, 10, [false, false, false], &[]);
        assert!(notes.is_empty());
    }
}
