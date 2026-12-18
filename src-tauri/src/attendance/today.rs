use crate::attendance::{
    model::{Summary, TodayPlan},
    time::{fmt_clock, CORE_END_MIN, CORE_START_MIN},
};

pub fn plan_today(summary: &Summary, arrival_min: i32, bonus: bool) -> TodayPlan {
    let needed_min = (summary.work_days as i32 + 1) * 480 - summary.total_min;
    let work_needed_min = needed_min - if bonus { 240 } else { 0 };
    let recognized_min = arrival_min.max(480);
    let already_met = work_needed_min <= 0;
    // break_applied 는 "월 목표로 계산한 퇴근 시각"에 점심 휴게 60분이 더해졌는지다(코어 보정 전 기준).
    // 코어 규칙으로 16:00 까지 올려도 이 값은 바꾸지 않는다: 16:00 은 계산이 아니라 고정 하한이라
    // 휴게를 더해 만든 시각이 아니기 때문이다(실제 기록 계산에서는 14:00 이후 퇴근이므로 휴게가 차감된다).
    let mut leave_min = recognized_min + work_needed_min;
    let break_applied = !already_met && leave_min > 840;
    if break_applied {
        leave_min += 60;
    }
    // 코어 근무: 가산(반차 등) 없는 일반 근무일은 월 목표를 이미 채웠어도 16:00 전에 퇴근할 수 없다.
    let core_hold = !bonus && (already_met || leave_min < CORE_END_MIN);
    if core_hold {
        leave_min = CORE_END_MIN;
    }
    TodayPlan {
        needed_min,
        work_needed_min,
        recognized_in: fmt_clock(recognized_min),
        leave_at: (!already_met || core_hold).then(|| fmt_clock(leave_min)),
        break_applied,
        already_met,
        half_day_notice: bonus,
        core_hold,
        core_late: !bonus && arrival_min > CORE_START_MIN,
    }
}

#[cfg(test)]
mod tests {
    use super::plan_today;
    use crate::attendance::model::Summary;

    fn summary(total_min: i32) -> Summary {
        Summary {
            work_days: 20,
            actual_days: 18,
            leave_days: 2,
            target_min: 9_600,
            total_min,
            diff_min: total_min - 9_600,
        }
    }

    #[test]
    fn plans_departure_with_break_and_half_day_credit() {
        let normal = plan_today(&summary(9_678), 510, false);
        assert_eq!(normal.leave_at.as_deref(), Some("16:12"));
        assert!(normal.break_applied);

        let half_day = plan_today(&summary(9_678), 510, true);
        assert_eq!(half_day.leave_at.as_deref(), Some("11:12"));
        assert!(!half_day.break_applied);
        assert!(half_day.half_day_notice);
    }

    #[test]
    fn recognizes_early_arrival_and_skips_target_when_already_met() {
        let early = plan_today(&summary(9_678), 460, false);
        assert_eq!(early.recognized_in, "08:00");
        // 15:42 로 계산되지만 코어 근무 종료(16:00)로 올라간다. 휴게는 보정 전 계산 기준으로 적용됨.
        assert_eq!(early.leave_at.as_deref(), Some("16:00"));
        assert!(early.core_hold);
        assert!(early.break_applied);
        assert!(!early.already_met);

        let met_bonus = plan_today(&summary(10_200), 510, true);
        assert!(met_bonus.already_met);
        assert_eq!(met_bonus.leave_at, None);
        assert!(!met_bonus.core_hold);
    }

    #[test]
    fn met_target_on_a_general_day_still_holds_until_core_end() {
        let met = plan_today(&summary(10_200), 510, false);
        assert!(met.already_met);
        assert_eq!(met.leave_at.as_deref(), Some("16:00"));
        assert!(met.core_hold);
        assert!(!met.break_applied);
    }

    #[test]
    fn leave_time_after_core_end_is_not_marked_as_core_hold() {
        let plan = plan_today(&summary(9_678), 510, false);
        assert_eq!(plan.leave_at.as_deref(), Some("16:12"));
        assert!(!plan.core_hold);
    }

    #[test]
    fn arriving_after_eleven_is_core_late_only_on_general_days() {
        assert!(plan_today(&summary(9_678), 690, false).core_late);
        assert!(!plan_today(&summary(9_678), 690, true).core_late);
        assert!(!plan_today(&summary(9_678), 660, false).core_late);
    }
}
