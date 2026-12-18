//! 휴가 현황: 연차 부여·사용·잔여(휴가 연도 기준)와 그 기간의 휴가 신청 내역 파싱·집계.
//!
//! 네트워크 없이 요청 본문을 만들고 응답을 읽는 순수 함수만 둔다. 조회(I/O)는 `groupware.rs`가 한다.
//! 숫자는 실제 응답에서 실수(`11.0`)로 오지만, 문자열("11")이어도 읽을 수 있게 느슨하게 파싱한다.

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::Value;

pub const ANNUAL_LEAVE_PATH: &str = "/human/common/annualleave/getAnnualLeaveInfoOfEmployee";
pub const APPLICATION_DETAILS_PATH: &str = "/human/common/attendapplication/getApplicationDetails";

const LINK_ANNUAL: &str = "1010";
const LINK_WELFARE: &str = "1110";
/// 0 진행중, 1 결재완료. 2 미상신·4 반려·5 임시보관 등은 휴가 현황에 보이지 않는다.
const STATE_PENDING: &str = "0";
const STATE_APPROVED: &str = "1";

fn compact(date: NaiveDate) -> String {
    date.format("%Y%m%d").to_string()
}

/// 기준일이 속한 휴가 연도(입사일 기준)의 연차 정보 요청. 시작·종료일에 같은 기준일을 넣는다.
pub fn annual_leave_request(company_code: &str, emp_code: &str, base: NaiveDate) -> Value {
    serde_json::json!({
        "coCd": company_code,
        "empCd": emp_code,
        "startDate": compact(base),
        "endDate": compact(base),
        "startTm": "",
        "endTm": "",
    })
}

/// 기간 안의 연차(1010)·복지휴가(1110) 신청 내역 요청. 진행중(0)·결재완료(1)·임시보관(5)을 받고,
/// 임시보관은 응답을 읽을 때 걸러 낸다.
pub fn leave_history_request(company_code: &str, emp_code: &str, from: NaiveDate, to: NaiveDate) -> Value {
    serde_json::json!({
        "coCd": company_code,
        "empCdList": [emp_code],
        "startDate": compact(from),
        "endDate": compact(to),
        "approStateList": ["0", "1", "5"],
        "linkAtCdList": [LINK_ANNUAL, LINK_WELFARE],
    })
}

/// 휴가 연도 하나의 연차 부여·사용 현황 (일 단위)
#[derive(Debug, PartialEq)]
pub struct AnnualLeave {
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub granted: f64,
    pub used: f64,
    pub remaining: f64,
    pub pending: f64,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LeaveLink {
    Annual,
    Welfare,
}

/// 신청서 하나(여러 날이어도 하나)에 해당하는 휴가 내역
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LeaveEntry {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub link: LeaveLink,
    pub days: f64,
    /// 결재 진행 중(아직 결재완료 전)
    pub pending: bool,
    /// 시작일이 오늘보다 뒤인 예정 휴가
    pub upcoming: bool,
}

/// 복지휴가 종류별 사용 현황
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WelfareUsage {
    pub kind: String,
    pub days: f64,
    pub count: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSummary {
    pub granted: f64,
    pub used: f64,
    pub remaining: f64,
    pub pending: f64,
}

/// 「휴가 현황」 화면이 받는 값
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LeaveStatus {
    pub period_start: String,
    pub period_end: String,
    /// 이 휴가 연도가 오늘을 포함하는지(다음 연도 버튼을 막는 데 쓴다)
    pub is_current: bool,
    pub annual: AnnualSummary,
    pub welfare: Vec<WelfareUsage>,
    pub history: Vec<LeaveEntry>,
}

/// 응답 본문에서 `resultData`를 꺼냅니다. `resultCode`가 0이 아니면 메시지와 함께 오류입니다.
fn result_data(body: &[u8]) -> Result<Value, String> {
    let mut response: Value = serde_json::from_slice(body)
        .map_err(|error| format!("그룹웨어 응답 형식을 인식할 수 없습니다: {error}"))?;
    let code = match response.get("resultCode") {
        Some(Value::Number(number)) => number.as_i64(),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    if code != Some(0) {
        let message = response.get("resultMsg").and_then(Value::as_str).unwrap_or_default();
        return Err(format!(
            "그룹웨어 조회에 실패했습니다: {message} (코드 {})",
            code.map_or_else(|| "알 수 없음".to_owned(), |code| code.to_string())
        ));
    }
    Ok(response.get_mut("resultData").map(Value::take).unwrap_or(Value::Null))
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

fn compact_date(value: Option<&Value>, field: &str) -> Result<NaiveDate, String> {
    let raw = text(value).ok_or_else(|| format!("{field} 값이 없습니다"))?;
    NaiveDate::parse_from_str(&raw, "%Y%m%d").map_err(|_| format!("{field} 값을 읽을 수 없습니다: '{raw}'"))
}

/// `getAnnualLeaveInfoOfEmployee` 응답에서 휴가 연도와 연차 부여·사용·잔여·결재 진행 중 일수를 읽습니다.
pub fn read_annual_leave(body: &[u8]) -> Result<AnnualLeave, String> {
    let data = result_data(body)?;
    if !data.is_object() {
        return Err("연차 정보가 응답에 없습니다".to_owned());
    }
    let required = |field: &str| {
        number(data.get(field)).ok_or_else(|| format!("연차 {field} 값을 읽을 수 없습니다"))
    };
    Ok(AnnualLeave {
        period_start: compact_date(data.get("applyStartDate"), "휴가 연도 시작일")?,
        period_end: compact_date(data.get("applyEndDate"), "휴가 연도 종료일")?,
        granted: required("totalCnt")?,
        used: required("usedCnt")?,
        remaining: required("unusedCnt")?,
        pending: number(data.get("progressCnt")).unwrap_or(0.0),
    })
}

/// 같은 신청서(appSq)의 하루치 행을 모으는 중간 값
struct Group {
    from: NaiveDate,
    to: NaiveDate,
    kind: String,
    link: LeaveLink,
    days: f64,
    pending: bool,
}

/// `getApplicationDetails` 응답을 신청서 단위 휴가 내역으로 묶어 시작일 순으로 돌려줍니다.
/// 상신취소 행(원본·취소 모두 `reportCancYn` Y)과 결재 진행중·결재완료가 아닌 행은 뺍니다.
pub fn read_leave_history(body: &[u8], today: NaiveDate) -> Result<Vec<LeaveEntry>, String> {
    let data = result_data(body)?;
    let rows = match data {
        Value::Array(rows) => rows,
        Value::Null => Vec::new(),
        _ => return Err("휴가 신청 내역 형식을 인식할 수 없습니다".to_owned()),
    };
    // appSq 첫 등장 순서를 유지하는 목록(신청서 수가 적어 선형 탐색으로 충분합니다).
    let mut groups: Vec<(String, Group)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if text(row.get("reportCancYn")).as_deref() == Some("Y") {
            continue;
        }
        let state = text(row.get("approState")).unwrap_or_default();
        if state != STATE_PENDING && state != STATE_APPROVED {
            continue;
        }
        let link = match text(row.get("linkAtCd")).as_deref() {
            Some(LINK_ANNUAL) => LeaveLink::Annual,
            Some(LINK_WELFARE) => LeaveLink::Welfare,
            _ => continue,
        };
        let date = compact_date(row.get("atDt"), "휴가일")?;
        let days = number(row.get("ycUseCnt")).unwrap_or(0.0);
        let key = text(row.get("appSq")).unwrap_or_else(|| format!("row-{index}"));
        match groups.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, group)) => {
                group.from = group.from.min(date);
                group.to = group.to.max(date);
                group.days += days;
            }
            None => groups.push((
                key,
                Group {
                    from: date,
                    to: date,
                    kind: text(row.get("atCdNm")).unwrap_or_else(|| "휴가".to_owned()),
                    link,
                    days,
                    pending: state == STATE_PENDING,
                },
            )),
        }
    }
    let mut entries: Vec<LeaveEntry> = groups
        .into_iter()
        .map(|(_, group)| LeaveEntry {
            from: group.from.format("%Y-%m-%d").to_string(),
            to: group.to.format("%Y-%m-%d").to_string(),
            kind: group.kind,
            link: group.link,
            days: group.days,
            pending: group.pending,
            upcoming: group.from > today,
        })
        .collect();
    entries.sort_by(|a, b| a.from.cmp(&b.from).then_with(|| a.to.cmp(&b.to)));
    Ok(entries)
}

/// 복지휴가 사용 현황을 종류별로 합칩니다. 결재 진행 중인 신청은 아직 쓴 것이 아니라서 뺍니다
/// (결재완료된 예정 휴가는 포함). 종류는 시작일이 빠른 순으로 처음 나온 차례를 따릅니다.
pub fn welfare_usage(history: &[LeaveEntry]) -> Vec<WelfareUsage> {
    let mut usage: Vec<WelfareUsage> = Vec::new();
    for entry in history.iter().filter(|entry| entry.link == LeaveLink::Welfare && !entry.pending) {
        match usage.iter_mut().find(|item| item.kind == entry.kind) {
            Some(item) => {
                item.days += entry.days;
                item.count += 1;
            }
            None => usage.push(WelfareUsage { kind: entry.kind.clone(), days: entry.days, count: 1 }),
        }
    }
    usage
}

pub fn build_status(annual: AnnualLeave, history: Vec<LeaveEntry>, today: NaiveDate) -> LeaveStatus {
    LeaveStatus {
        period_start: annual.period_start.format("%Y-%m-%d").to_string(),
        period_end: annual.period_end.format("%Y-%m-%d").to_string(),
        is_current: annual.period_start <= today && today <= annual.period_end,
        annual: AnnualSummary {
            granted: annual.granted,
            used: annual.used,
            remaining: annual.remaining,
            pending: annual.pending,
        },
        welfare: welfare_usage(&history),
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn row(app_sq: i64, at_dt: &str, link: &str, kind: &str, days: f64, state: &str, cancel: &str) -> String {
        format!(
            r#"{{"appSq":{app_sq},"atDt":"{at_dt}","linkAtCd":"{link}","atCdNm":"{kind}","ycUseCnt":{days},"approState":"{state}","reportCancYn":"{cancel}"}}"#
        )
    }

    fn body(rows: &[String]) -> Vec<u8> {
        format!(r#"{{"resultCode":0,"resultMsg":null,"resultData":[{}]}}"#, rows.join(",")).into_bytes()
    }

    #[test]
    fn builds_request_bodies() {
        let annual = annual_leave_request("1000", "250000", date(2026, 12, 18));
        assert_eq!(annual["coCd"], "1000");
        assert_eq!(annual["empCd"], "250000");
        assert_eq!(annual["startDate"], "20261218");
        assert_eq!(annual["endDate"], "20261218");
        let history = leave_history_request("1000", "250000", date(2026, 9, 22), date(2027, 9, 21));
        assert_eq!(history["empCdList"][0], "250000");
        assert_eq!(history["startDate"], "20260922");
        assert_eq!(history["endDate"], "20270921");
        assert_eq!(history["approStateList"], serde_json::json!(["0", "1", "5"]));
        assert_eq!(history["linkAtCdList"], serde_json::json!(["1010", "1110"]));
    }

    #[test]
    fn reads_annual_leave_numbers_and_period() {
        let json = r#"{"resultCode":0,"resultMsg":"","resultData":{"applyStartDate":"20260922","applyEndDate":"20270921","totalCnt":16.0,"usedCnt":5.0,"unusedCnt":11.0,"progressCnt":0.5}}"#;
        let annual = read_annual_leave(json.as_bytes()).unwrap();
        assert_eq!(
            annual,
            AnnualLeave {
                period_start: date(2026, 9, 22),
                period_end: date(2027, 9, 21),
                granted: 16.0,
                used: 5.0,
                remaining: 11.0,
                pending: 0.5,
            }
        );
    }

    #[test]
    fn reads_annual_leave_numbers_given_as_text_and_missing_progress() {
        let json = r#"{"resultCode":"0","resultData":{"applyStartDate":"20250922","applyEndDate":"20260921","totalCnt":"11","usedCnt":"10.5","unusedCnt":"0.5"}}"#;
        let annual = read_annual_leave(json.as_bytes()).unwrap();
        assert_eq!(annual.used, 10.5);
        assert_eq!(annual.remaining, 0.5);
        assert_eq!(annual.pending, 0.0);
    }

    #[test]
    fn reports_failed_annual_leave_responses() {
        assert!(read_annual_leave(br#"{"resultCode":-1,"resultMsg":"denied"}"#)
            .unwrap_err()
            .contains("denied"));
        assert!(read_annual_leave(br#"{"resultCode":0,"resultData":null}"#).is_err());
        assert!(read_annual_leave(br#"{"resultCode":0,"resultData":{"applyStartDate":"20260922"}}"#).is_err());
        assert!(read_annual_leave(b"not json").is_err());
    }

    #[test]
    fn groups_multi_day_applications_by_app_sq() {
        let rows = body(&[
            row(100, "20261203", "1010", "연차", 1.0, "1", "N"),
            row(100, "20261204", "1010", "연차", 1.0, "1", "N"),
            row(90, "20261110", "1010", "오전반차", 0.5, "1", "N"),
        ]);
        let entries = read_leave_history(&rows, date(2026, 12, 18)).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].from, "2026-11-10");
        assert_eq!(entries[0].kind, "오전반차");
        assert_eq!(entries[0].days, 0.5);
        assert_eq!(entries[1].from, "2026-12-03");
        assert_eq!(entries[1].to, "2026-12-04");
        assert_eq!(entries[1].days, 2.0);
        assert_eq!(entries[1].link, LeaveLink::Annual);
    }

    #[test]
    fn excludes_cancelled_applications_and_both_cancel_rows() {
        let rows = body(&[
            row(1, "20260428", "1010", "연차", 1.0, "1", "Y"),
            row(2, "20260428", "1010", "연차", -1.0, "1", "Y"),
            row(3, "20260511", "1010", "연차", 1.0, "1", "N"),
        ]);
        let entries = read_leave_history(&rows, date(2026, 12, 18)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].from, "2026-05-11");
    }

    #[test]
    fn keeps_only_pending_and_approved_states() {
        let rows = body(&[
            row(1, "20261201", "1010", "연차", 1.0, "0", "N"),
            row(2, "20261202", "1010", "연차", 1.0, "1", "N"),
            row(3, "20261203", "1010", "연차", 1.0, "2", "N"),
            row(4, "20261204", "1010", "연차", 1.0, "4", "N"),
            row(5, "20261205", "1010", "연차", 1.0, "5", "N"),
        ]);
        let entries = read_leave_history(&rows, date(2026, 12, 18)).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].pending);
        assert!(!entries[1].pending);
    }

    #[test]
    fn flags_upcoming_leave_after_today() {
        let rows = body(&[
            row(1, "20261217", "1010", "연차", 1.0, "1", "N"),
            row(2, "20261218", "1010", "연차", 1.0, "1", "N"),
            row(3, "20261231", "1110", "단축(명절,연마지막날)", 1.0, "1", "N"),
        ]);
        let entries = read_leave_history(&rows, date(2026, 12, 18)).unwrap();
        let upcoming: Vec<bool> = entries.iter().map(|entry| entry.upcoming).collect();
        assert_eq!(upcoming, vec![false, false, true]);
    }

    #[test]
    fn reads_numbers_in_rows_given_as_text_and_skips_unknown_links() {
        let rows = r#"{"resultCode":0,"resultData":[
            {"appSq":"7","atDt":"20261201","linkAtCd":"1010","atCdNm":"오후반차","ycUseCnt":"0.5","approState":"1","reportCancYn":"N"},
            {"appSq":"8","atDt":"20261202","linkAtCd":"9999","atCdNm":"기타","ycUseCnt":1.0,"approState":"1","reportCancYn":"N"}
        ]}"#;
        let entries = read_leave_history(rows.as_bytes(), date(2026, 12, 18)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].days, 0.5);
    }

    #[test]
    fn aggregates_welfare_usage_by_kind_without_pending() {
        let rows = body(&[
            row(1, "20260105", "1110", "생일휴가", 1.0, "1", "N"),
            row(2, "20260301", "1110", "Day Off", 1.0, "1", "N"),
            row(3, "20260601", "1110", "Day Off", 0.5, "1", "N"),
            row(4, "20261224", "1110", "Day Off", 1.0, "0", "N"),
            row(5, "20260201", "1010", "연차", 1.0, "1", "N"),
        ]);
        let history = read_leave_history(&rows, date(2026, 12, 18)).unwrap();
        let usage = welfare_usage(&history);
        assert_eq!(
            usage,
            vec![
                WelfareUsage { kind: "생일휴가".to_owned(), days: 1.0, count: 1 },
                WelfareUsage { kind: "Day Off".to_owned(), days: 1.5, count: 2 },
            ]
        );
    }

    #[test]
    fn reports_failed_history_responses_and_accepts_empty() {
        assert!(read_leave_history(br#"{"resultCode":-1,"resultMsg":"denied"}"#, date(2026, 12, 18))
            .unwrap_err()
            .contains("denied"));
        assert!(read_leave_history(br#"{"resultCode":0,"resultData":null}"#, date(2026, 12, 18))
            .unwrap()
            .is_empty());
        assert!(read_leave_history(br#"{"resultCode":0,"resultData":[]}"#, date(2026, 12, 18))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn builds_status_with_current_period_flag() {
        let annual = AnnualLeave {
            period_start: date(2026, 9, 22),
            period_end: date(2027, 9, 21),
            granted: 16.0,
            used: 5.0,
            remaining: 11.0,
            pending: 0.0,
        };
        let status = build_status(annual, Vec::new(), date(2026, 12, 18));
        assert!(status.is_current);
        assert_eq!(status.period_start, "2026-09-22");
        assert_eq!(status.annual.remaining, 11.0);
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["periodEnd"], "2027-09-21");
        assert_eq!(json["isCurrent"], true);
        let previous = AnnualLeave {
            period_start: date(2025, 9, 22),
            period_end: date(2026, 9, 21),
            granted: 11.0,
            used: 10.0,
            remaining: 1.0,
            pending: 0.0,
        };
        assert!(!build_status(previous, Vec::new(), date(2026, 12, 18)).is_current);
    }
}
