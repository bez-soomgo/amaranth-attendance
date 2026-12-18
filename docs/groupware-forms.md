# 그룹웨어 결재 양식 자동 입력 조사 (Amaranth 10, gwa.soomgo.com)

조사일 2026-11-20. 읽기 전용으로 조사했다(상신·저장·임시저장 없음). 화면은 모두 React 16 계열(`__reactInternalInstance$…`)이고, 더존 OBT 컴포넌트(`OBTDatePickerRebuild`, `OBTButton`, `OBTDataGrid`=RealGridJS 1.1.36)를 쓴다.

## 공통 사항

- **두 양식 모두 같은 페이지 안에서 열린다**(hash 라우트 변경). 양식 진입 시 `window.open` 호출 없음(확인됨, `window.open` 후킹으로 확인).
- **직접 URL 진입 가능**(확인됨). 단, 이미 탭이 열린 상태에서 hash 만 바꾸면 현재 활성 탭으로 되돌아간다. 새로 로드(about:blank → URL)하면 해당 양식이 바로 열린다.
- 클래스 이름에 빌드 해시(`__ccItF`, `__k2YuT`)가 붙어 있으니 `[class*="OBTDatePickerRebuild_inputYMD"]` 처럼 부분 일치로 찾거나, 표의 `th` 글자(예 `휴가기간`)로 행을 찾는 방식이 안전하다.
- **OBT 날짜 입력은 네이티브 setter + `input`/`change` 이벤트로는 반영되지 않는다**(확인됨: blur 시 원래 값으로 되돌아감). 대신 React fiber 를 따라 올라가 `value:{from,to}` 를 가진 컴포넌트의 `props.onChange({value:{from:'YYYYMMDD',to:'YYYYMMDD'}})` 를 부르면 반영된다(확인됨, 재계산 API 호출까지 발생).
- 일반 텍스트 입력(OBTTextField)은 네이티브 setter + `input` 이벤트(bubbles)로 React 상태까지 반영된다(확인됨).
- 근태신청서 화면에 처음 들어가면 「공지사항」 모달이 뜬다. X 로 닫아야 조작 가능. 닫을 때 `/system/common/iniWrite`(`NOTICE_HPD0110_221`) 로 공지 읽음 표시가 저장된다(문서 저장은 아님).

---

## 양식 1 — 연차휴가신청서

### URL

```
https://gwa.soomgo.com/#/HP/HPD0110/HPD0110?MicroModuleCode=eap&docWidth=1035&formDTp=HP_HPD0110_00011&formId=36
```

- 메뉴: 임직원업무관리 > 근태관리 > 근태신청 > 근태신청서(HPD0110). 왼쪽 「근태신청서 양식 선택」 목록에서 연차휴가신청서가 선택된 상태로 열린다.
- 연차휴가신청서의 근태 연동코드 `linkAtCd=1010`, 연동 프로세스 `HP_HPD0110_00011`, 결재 양식 `formId=36`.

### 필드

| 필드 | 선택자 | 입력 방식 | 프로그램 입력 가능 여부 |
|---|---|---|---|
| 휴가구분 | `th` 글자 `휴가구분` 행의 `button`(글자 `연차`/`오전반차`/`오후반차`, `OBTButtonGroup_button`) | 버튼 그룹. 선택된 버튼에 `OBTButtonGroup_focus__…` 클래스. 코드: 연차 `1101`, 오전반차 `1102`, 오후반차 `1103` | 확인됨 — `button.click()` 로 바뀌고 시간·일수 재계산 API 호출됨. `<form>` 밖이라 `type=submit` 이어도 제출 안 됨 |
| 휴가기간(시작~종료) | `th` `휴가기간` 행의 `input[class*="OBTDatePickerRebuild_inputYMD"]` 2개 | OBT 기간 날짜 선택기. 화면 형식 `YYYY-MM-DD`, 내부 값 `{from:'YYYYMMDD', to:'YYYYMMDD'}` | 확인됨 — fiber 의 `onChange({value:{from,to}})` 만 동작. 네이티브 setter 는 안 됨 |
| 신청일수 | 같은 행 비활성 input | 자동 계산(연차 1, 반차 0.5, 2일이면 2) | 읽기 전용(자동) |
| 시작/종료시간 | `th` `시작/종료시간` 행 `OBTTimePicker2` | 반차일 때만 표시·활성. 오전반차 09:00~13:00, 오후반차는 근무 설정에 따라 자동 | 자동 채움 확인됨(수정은 미확인) |
| 신청시간 | 비활성 input | 자동(연차 08시간 00분, 반차 04시간 00분) | 읽기 전용(자동) |
| 대상자 | `input[placeholder="사원코드도움"]` | 코드도움. 기본값 본인(사번. 이름) | 기본값 그대로 쓰면 됨 |
| 비고(사유) | `th` `비고(사유)` 행 `input` | 일반 텍스트, 기본값 빈칸 | 확인됨 — 네이티브 setter + `input` 이벤트로 React 상태 반영 |

- 하단 버튼: `추가신청`, `신청완료`. **신청완료는 누르지 않았다.**
- 기본 상태: 휴가구분 강조 없음(값은 연차 기준 1일·8시간), 기간 = 오늘~오늘, 사유 빈칸.
- **`selectedKindCode()` 구현 주의**: 휴가구분 버튼 자신의 React fiber props 에도 `value`(자신의 코드)가 항상 있고, 거기에는 `labelText` 도 함께 있다. 그룹(버튼 그룹) 컴포넌트의 `value` 가 실제 선택값이고, 미선택 상태에선 빈 문자열이다. 조상 fiber 를 올라가며 "문자열 `value` 를 가진 첫 fiber"로만 찾으면 버튼 자신(늘 `value` 있음)에서 멈춰 버려 항상 "선택됨"으로 잘못 판정한다. `labelText` 가 있는 fiber(=버튼 자신)는 건너뛰고 그 다음 조상에서 찾아야 한다(복지휴가신청서에도 같은 구조라 이 수정이 그대로 적용됨, `leave.js` 참고).

### 결재선·두 번째 화면 — 미확인

- `신청완료` 의 핸들러는 `handleChangeStateOfClickAction("step1CompleteButton")` 뿐이라 이후 흐름은 코드로 끝까지 따라가지 못했다(미확인).
- eap 번들에는 결재 작성 화면을 `windowOpen("UBAP001", {formId, MicroModuleCode:"eap"}, "width=…,height=…")` → `window.open("/#/popup?callComp=UBAP001…")` 로 **새 창**으로 여는 코드가 있다. 연차 신청완료 뒤 결재 작성 창도 이 팝업일 가능성이 높다(미확인). Tauri 웹뷰는 `window.open` 처리(새 창 허용 또는 같은 창 이동)가 필요할 수 있다.
- 결재선 기본값은 결재 작성 화면에서만 보이므로 미확인.

### 관찰한 API(읽기용)

- `POST /human/common/attendapplication/getApplicationBaseInfo` — 근태 코드 목록(`attendCodeList`: atCd·atNm·linkAtCd·outProcessId)
- `POST /human/common/attendapplication/getStartTmEndTmByWorkType` — 휴가구분·날짜별 시작/종료시간
- `POST /human/common/attendapplication/calculateApplicationDays` — 신청일수 계산
- `POST /human/common/annualleave/getAnnualLeaveInfoOfEmployee` — 잔여 연차
- `POST /human/attendapplication/getHeaderStats`, `/human/attendapplication/at00001` — 상단 현황·신청 내역

### 권장 자동화 순서

1. 웹뷰를 위 URL 로 새로 로드 → `th` `휴가구분` 이 나타날 때까지 대기.
2. 공지사항 모달이 있으면 X 클릭.
3. 휴가구분 버튼 `.click()` (연차/오전반차/오후반차).
4. 휴가기간: fiber `onChange({value:{from,to}})` (아래 코드). 휴가구분을 먼저 고르고 날짜를 넣는다(구분 변경 시 시간 재계산).
5. 사유 입력(선택).
6. `신청완료` 는 사용자가 직접 누르게 둔다.

```js
// 휴가기간 설정 (YYYYMMDD)
function setLeavePeriod(from, to) {
  const th = [...document.querySelectorAll('th')].find(t => t.textContent.trim() === '휴가기간');
  const el = th.closest('tr').querySelector('input');
  const key = Object.keys(el).find(k => k.startsWith('__reactInternalInstance') || k.startsWith('__reactFiber'));
  for (let f = el[key]; f; f = f.return) {
    const p = f.memoizedProps;
    if (p && p.value && p.value.from !== undefined && p.onChange) { p.onChange({ value: { from, to } }); return true; }
  }
  return false;
}
// 텍스트 입력
function setText(input, v) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, v);
  input.dispatchEvent(new Event('input', { bubbles: true }));
}
```

---

## 양식 2 — 동아리 활동 내역서 (지출결의서 계열)

### URL

```
https://gwa.soomgo.com/#/HP/APB1020/APB1020?MicroModuleCode=eap&docWidth=1035&formDTp=APB1020_00001&formId=201
```

- 결재작성 > 인사관련문서 > 동아리 활동 내역서 를 누르면 임직원업무관리 > 지출결의서작성(APB1020) 화면으로 이동하고 양식목록에서 「동아리 활동 내역서」가 선택된다(`rowForm.formId=201`).
- 양식을 연 것만으로는 임시 문서가 생기지 않는다(확인됨: 저장 API 호출 없음, 페이지 상태 `imsiDoc.docId` 빈 값).

### 지출정보 필드

| 필드 | 선택자 | 입력 방식 | 프로그램 입력 가능 여부 |
|---|---|---|---|
| 회계처리일자 | `th` 글자가 `회계처리일자` 로 끝나는 행의 `input[class*="OBTDatePickerRebuild_inputYMD"]` | OBT 단일 날짜 선택기, 기본값 오늘(`YYYY-MM-DD`) | 기본값이 오늘이라 입력 불필요. 바꿔야 하면 fiber onChange 방식(미확인) |
| 제목 | `th` `제목` 다음 칸의 `input` | 텍스트(필수, 분홍 배경) | 확인됨 — 네이티브 setter + `input` 이벤트로 `state.expend.head.docTitle` 반영 |
| 회계단위 | `input[placeholder="사업장코드"]` | 기본 `1000. (주)브레이브모바일` | 기본값 사용 |
| 전표처리구분 | radio `Y`(지출결의서별)/`N`(지출내역별, 기본) | 라디오 | 건드릴 필요 없음 |
| 자금집행전용 | radio `1`(부, 기본)/`0`(여) | 라디오 | 건드릴 필요 없음 |
| 카드사용내역 버튼 | 글자 `카드사용내역` 인 `button` | 페이지 안 모달(`.dialog_data`) 열기 | 확인됨 — `.click()` 으로 열림, `window.open` 없음 |

### 카드사용내역 팝업 구조

| 요소 | 선택자/접근 | 비고 | 프로그램 입력 가능 여부 |
|---|---|---|---|
| 팝업 루트 | `.dialog_data` | 제목 「카드사용 내역」 | — |
| 지출일자 기간 | `.dialog_data input[class*="OBTDatePickerRebuild_inputYMD"]` 2개 | 기본값 이번 달 1일~오늘 | 확인됨 — fiber onChange `{value:{from,to}}` 로 변경 |
| 조회 | `.dialog_data` 안 글자 `조회` 버튼 | 기간 바꾼 뒤 눌러야 목록 갱신 | 확인됨 — `.click()` |
| 탭 | `미반영`(기본) / `반영완료` | 미반영만 가져올 수 있음 | — |
| 카드 목록(왼쪽) | `.dialog_data li.type1` (카드 이름 글자로 찾음) | 첫 항목 「전체」, 그 아래 카드별 | 확인됨 — `li.click()` 으로 선택, 오른쪽 그리드 갱신 |
| 사용 내역 그리드(오른쪽) | canvas(RealGrid). 팝업 컴포넌트 `state.cardDataGridTab1`(OBTDataGrid 인터페이스) | 열: 지출일자·거래처·사업자번호·공급가액·부가세·금액·승인번호 … | 확인됨 — `grid.checkAll(true)` 로 전체 체크(체크 수 = 행 수). 헤더 체크박스는 canvas 라 DOM 클릭 대상 아님 |
| 확인 / 취소 | 글자 `확인` / `취소` 버튼 | | **확인은 누르지 않았다**(아래 차단 요소 참고) |

이 사용자에게 보이는 카드:

- 카드 5장(업무용·실활동비·해외결제·동아리 카드). 이름과 번호는 적지 않는다.
- 동아리 카드 이름에는 `동아리` 와 동아리명이 들어간다. 앱은 설정한 「카드 이름」 글자가 들어간 항목을 고른다.

2026-01-01~2026-11-20 미반영 탭 기준 동아리 카드 사용 내역은 0건이라, 동아리 카드로 행 선택·반영은 시험하지 못했다(다른 카드로 선택·전체 체크까지만 확인).

### 지출내역 그리드

- **canvas 기반 RealGridJS**(`window.RealGridJS`, `window.Grids` 존재). DOM 셀이 없어 셀 클릭·타이핑으로 넣기 어렵다.
- canvas 의 부모 div 에서 fiber 를 올라가면 `memoizedProps.interface` 가 OBTDataGrid 인터페이스다(`getRowCount`, `getRow`, `getValue`, `setValue`, `getColumns`, `checkAll`, `getCheckedIndexes` 등). 같은 객체를 페이지 컴포넌트 `state.component.grid` 로도 얻을 수 있다.
- 페이지 컴포넌트: fiber 를 올라가 `stateNode.handle.change` 가 있는 것. `state.expend.head`(제목·회계처리일자 등), `state.expend.detail`(지출내역 행) 을 가진다.
- 주요 열: `cashNm`(용도, codePicker) + 숨은 `cashCd`, `rmkDc`(내용, text), `supAm`/`vatAm`/`sumAm`, `attrNm`(증빙) …
- **용도는 코드도움(codePicker)** — `ACASHCD_TYPE_CODE`. 이 양식(formId 201)에 연결된 용도는 하나뿐: `typeCd 2204 / 복리후생비_동아리`(목록 API `POST /personal/APCodePicker/ApAcashcdTypeCode` 응답). 선택 시 코드도움 콜백이 `handle.change.cashType(rowIndex, item)` 를 불러 `cashNm`·`cashCd`·각종 플래그를 넣는다.

| 필드 | 접근 | 입력 방식 | 프로그램 입력 가능 여부 |
|---|---|---|---|
| 용도 | `page.handle.change.cashType(row, {typeCd:'2204', typeNm:'복리후생비_동아리', deductFg:'', taxFg:'', nonsubTy:'', deptCheckYn:'N', pjtCheckYn:'N', budgetCheckYn:'N', trcdCheckYn:'N', accountCheckYn:'N', carYn:'N'})` | codePicker(팝업 검색) 대신 콜백 직접 호출 | 확인됨 — 그리드와 `state.expend.detail[row]` 모두 `cashNm=복리후생비_동아리`, `cashCd=2204` 로 반영 |
| 내용 | `grid.setValue(row, 'rmkDc', '동아리명_동아리활동')` | 텍스트 셀 | 확인됨 — 그리드·상태 모두 반영 |

시험 값은 모두 빈 값으로 되돌렸다. 기본 빈 행 1개 상태에서 시험했으므로, 카드 내역을 실제로 가져온 행에서의 동작(검증결과 「적합」 전환 등)은 미확인.

### 차단 요소

1. **카드사용내역 팝업의 「확인」이 서버 쓰기를 동반할 수 있다.** `cardConfirm` 은 선택 행을 지출내역에 넣은 뒤 `createImgFg=7` 설정 때문에 영수증 이미지 생성 과정(`handle.img.startImgProcess`)을 돈다. 이 과정은 `POST /personal/APB1020/0ap01004`(로그 기록)을 부르고 html2canvas 로 이미지를 만들어 첨부로 올리는 것으로 보인다. 문서 저장은 아니지만 서버 쓰기라 시험하지 않았다(미확인). 자동화에서는 「확인」까지는 사용자가 누르게 하거나, 사용자 동의 후 실행하는 편이 안전하다.
2. 카드 조회 API 요청 바디 일부가 암호화(`@!E!@…@!E!@`)되어 있어 API 를 직접 부르는 방식은 어렵다. UI(fiber) 조작이 현실적이다.
3. 동아리 카드 미반영 내역이 0건이라 실제 동아리 행 흐름은 미확인.
4. 화면 폭이 좁으면 지출내역 그리드 영역이 접혀 보이지 않는다(데이터 조작에는 영향 없음).

### 결재상신 후 두 번째 화면 — 미확인

- `결재상신` 은 페이지 공통 기능 버튼(`handleFunctionButtonClick`)이다. 결재 쪽 콜백 `handle.approval.approvalListDataMake({linkKey, approKey, menuCode})` 가 지출 데이터를 `api.setExpend` 로 **저장**한다. 즉 결재 작성 화면(eap)이 열리고 연동 키가 돌아온 시점에 지출결의 데이터가 저장되는 구조로 보인다(미확인).
- eap 번들 코드상 결재 작성 화면은 `/#/popup?callComp=UBAP001&formId=…&MicroModuleCode=eap` 를 `window.open` 으로 띄우는 **새 창**일 가능성이 높다(미확인). 파란 영역(참석자·인원·예산)은 그 창의 본문 편집기(HTML 양식) 안에 있을 것으로 보이며, 선택자·입력 방식은 미확인.

### 권장 자동화 순서

1. 웹뷰를 위 URL 로 새로 로드 → `카드사용내역` 버튼이 나타날 때까지 대기.
2. 제목: 네이티브 setter + `input` 이벤트로 `[동아리] [동아리명] ○월 활동 내역서`.
3. 회계처리일자: 기본값(오늘) 유지.
4. `카드사용내역` 클릭 → `.dialog_data` 대기 → 기간 fiber onChange(대상 월 1일~말일) → `조회` 클릭 → 응답 대기(약 2~3초, 또는 카드 목록 갱신 감시).
5. 카드 목록에서 이름에 `동아리` 가 들어간 `li` 클릭 → `state.cardDataGridTab1.checkAll(true)`.
6. `확인` 은 사용자 확인 후(차단 요소 1).
7. 지출내역 각 행(`grid.getRowCount()`)에 `cashType(row, 용도 2204)` + `setValue(row,'rmkDc','동아리명_동아리활동')`.
8. `결재상신` 이후는 사용자가 진행(두 번째 화면 미확인).

```js
// 지출결의 페이지 컴포넌트와 그리드 찾기
function getExpendPage() {
  let el = document.querySelector('canvas');
  while (el && !Object.keys(el).some(k => k.startsWith('__reactInternalInstance'))) el = el.parentElement;
  let f = el[Object.keys(el).find(k => k.startsWith('__reactInternalInstance'))];
  while (f && !(f.stateNode && f.stateNode.handle && f.stateNode.handle.change)) f = f.return;
  return f && f.stateNode; // .state.component.grid = 지출내역 그리드
}
// 카드 팝업 컴포넌트 찾기 (팝업이 열린 뒤)
function getCardDialog() {
  const el = document.querySelector('.dialog_data input');
  let f = el[Object.keys(el).find(k => k.startsWith('__reactInternalInstance'))];
  while (f && !(f.stateNode && f.stateNode.onClickCard)) f = f.return;
  return f && f.stateNode; // .state.cardDataGridTab1 = 사용 내역 그리드, .state.Tab1.cardList = 카드 목록
}
```

### 관찰한 API(읽기용)

- `POST /personal/APB1020New/0ap00028` — 양식 설정(formId 201)
- `POST /personal/APCodePicker/ApAcashcdTypeCode` — 용도 코드 목록
- `POST /personal/APB1020New/0ap00008`, `0ap00029`, `0ap00030` — 카드 목록·카드 사용 내역 조회(일부 바디 암호화)
- `POST /system/financialApi/selectGisuData` — 회계처리일자 기수
- `POST /personal/APB1020New/0ap00001` — 기존 지출결의 문서 목록
- (쓰기, 호출 안 함) `POST /personal/APB1020/0ap01004` — 카드 반영 시 이미지 처리 로그

---

## 양식 3 — 복지휴가신청서

조사일 2026-12-01. 연차휴가신청서와 같은 근태신청서 화면(HPD0110)의 다른 근태신청서 양식이다. 읽기 전용으로 조사했다(신청완료·결재상신 누르지 않음).

### URL

```
https://gwa.soomgo.com/#/HP/HPD0110/HPD0110?MicroModuleCode=eap&docWidth=1035&formDTp=HP_HPD0110_00101&formId=204
```

- 연차휴가신청서와 같은 페이지(HPD0110), 직접 URL 진입으로 복지휴가신청서가 바로 열린다(확인됨). 왼쪽 「근태신청서 양식 선택」목록에서 선택된 상태가 된다고 추정(화면 자체는 확인, 목록 강조까지는 미확인).
- 복지휴가신청서의 연동 프로세스 `formDTp=HP_HPD0110_00101`, 결재 양식 `formId=204` (연차휴가신청서는 각각 `HP_HPD0110_00011`·`36`).
- 들어가면 연차휴가신청서와 같은 「공지사항」모달이 뜬다(확인됨).

### 필드

행 `th` 글자가 연차휴가신청서와 다르다. 괄호는 연차휴가신청서 쪽 이름이다.

| 필드 | 선택자 | 입력 방식 | 비고 |
|---|---|---|---|
| 근태구분 (휴가구분) | `th` `근태구분` 행의 `button`(버튼 그룹) | 버튼 그룹, `button.click()` | 코드: 장기근속휴가 `1012`, 리프레쉬(2,4주년 조정대상자) `1015`(괄호 앞 공백 있음), 생일휴가 `1013`, 건강검진 `1014`, 포상휴가 `1017`, 단축(명절,연마지막날) `1016`, Day Off `1018` |
| 신청기간 (휴가기간) | `th` `신청기간` 행의 `input[class*="OBTDatePickerRebuild_inputYMD"]` 2개 | 연차휴가신청서와 같은 OBT 기간 날짜 선택기, fiber `onChange({value:{from,to}})` | 기본값 오늘~오늘 |
| 신청일수 | 같은 행 비활성 input | 자동 계산 | 종일 1, 오전/오후 0.5 |
| 시작/종료시간 | `th` `시작/종료시간` 행의 드롭다운(`list`·`onChange`·`value` props를 가진 fiber) | `list` = `[{value:'ALL',labelText:'종일'},{value:'AM',labelText:'오전'},{value:'PM',labelText:'오후'},{value:'NA',labelText:'직접입력'}]`. `fiber.props.onChange({value:'AM'})` 로 반영(확인됨) | Day Off 를 뺀 근태구분을 고르면 값이 `'NA'`(시간 빈칸)로 바뀐다. AM → 09:00~13:00·0.5일, PM → 14:00~18:00·0.5일, ALL → 09:00~18:00·1일. Day Off 는 이 드롭다운이 없고 시간이 자동으로 09:00~18:00 이 된다 |
| 신청시간 | 비활성 input | 자동(ALL 08시간 00분, AM/PM 04시간 00분) | 읽기 전용 |
| 대상자 | 연차휴가신청서와 동일 | 기본값 본인 | 기본값 그대로 쓰면 됨 |
| 비고(사유) | 연차휴가신청서와 동일 | 일반 텍스트 | — |

- 순서: 근태구분을 먼저 누르고 신청기간을 넣은 뒤 시간을 고른다(날짜를 바꾸면 재계산될 수 있어 신청완료 전에 근태구분·시간을 다시 확인한다 — 연차휴가신청서가 휴가구분을 다시 확인하는 것과 같다).
- 잔여일수가 신청일수 옆에 보이고, 초과 신청은 그룹웨어 쪽에서 막는다(안내창 글자만 그대로 보여 주면 된다).

### 신청완료·결재상신 — 미확인

- 하단 버튼(`추가신청`·`신청완료`)과 「공지사항」모달까지는 연차휴가신청서와 같은 화면·구성 요소라 신청완료 뒤 결재상신 화면도 같은 컴포넌트일 가능성이 높다(**미확인**: 실제로 신청완료를 눌러 결재상신 화면까지 가 보지 않았다). `leave.js` 는 연차휴가신청서와 같은 신청완료→결재상신 로직을 그대로 쓴다.

### `selectedKindCode()` 공유

양식 1의 주의사항과 동일하다 — 근태구분 버튼도 자신의 fiber props 에 `value`+`labelText` 를 함께 가지고 있어, `labelText` 가 있는 fiber 는 건너뛰고 그 다음 조상(그룹)에서 선택값을 읽어야 한다.

## 양식 4 — 자기계발비 (교육/도서)

조사일 2026-12-18. 읽기 전용으로 조사했다(보관·상신 없음). 아래 「확인됨」은 라이브 그룹웨어 화면·저장된 문서(익명화 사본)에서 본 것이고, 「미확인」은 앱이 실제로 동작시켜 보지 못한 것이다.

### 양식 정보

- 결재 양식 `formId=180` 「자기계발비(교육/도서)」, `form_d_tp=1001`(확인됨). 지출결의(APB1020) 화면이 **아니다**.
- 근태·지출 화면 없이 결재 작성 창(UBAP001)이 바로 열린다. 연차 신청완료 뒤 뜨는 결재 작성 창과 같은 창 유형이다(그 창에서 첨부 스크립트 `attach.js` 가 동작함은 확인됨).

```
https://gwa.soomgo.com/#/popup?formId=180&MicroModuleCode=eap&callComp=UBAP001&popupUUID=<uuid>
```

- **기안 창에 이 주소를 직접 불러오면 양식이 열리는지는 미확인.** 앱은 이것을 기본 경로로 구현했고(`draft.rs` `self_dev_path`, `popupUUID` 는 열 때마다 새 uuid), 열리지 않으면 「제목칸이나 본문 표를 찾지 못했습니다(주소·제목칸·표·iframe 수)」로 멈춘다. 다른 경로로 바꿔 시도하지 않는다.

### 필드

| 필드 | 선택자 | 입력 방식 | 비고 |
|---|---|---|---|
| 제목 | `div.docTitleBox input` | OBTTextField, 네이티브 setter + `input` 이벤트(`onChange → updateDraftData({doc_title})`) | 기본값 「자기계발비(교육/도서)」. 입력 뒤 값을 읽어 확인한다 |
| 본문 | dzEditor 안 `table.detail-table` | — | `tbody` 에 항목 행 10개 + `tr.sum-row`. 편집기가 iframe 안에 있는지는 **미확인**이라 문서와 같은 출처 iframe 의 문서를 모두 찾는다 |
| 교육명·도서명 | 행의 `input.detail-input[name^="item_name_"]` | 일반 input | 저장된 문서에는 `value="…"` 속성으로 들어 있다 |
| 신청 사유 | 행의 `textarea.detail-textarea[name^="reason_"]` | 일반 textarea | 저장된 문서에는 본문 글자와 `value` 속성 양쪽에 들어 있다 |
| 교육 링크·도서 출판사 | 행의 `input.detail-input[name^="link_publisher_"]` | 일반 input | `value` 속성 |
| 금액 | 행의 `td[dze_format_separator=","] > p` | 입력칸이 아니라 편집 가능한 표 칸 | 저장된 문서에는 `<p>27,000</p>` 처럼 쉼표 서식 글자로 들어 있다 |
| 합계 | `tr.sum-row` 의 `td[data-dze-formula]` (`=SUM(D2:D11)`) | 같은 표 칸 | 자동 계산 식이 걸린 칸 |

- 6~10번째 행은 이름이 모두 `_5` 로 중복된다(확인됨). 그래서 이름이 아니라 `tbody` 안 **행 순서**로 고른다.
- 편집기가 HTML 로 직렬화할 때 입력값이 남도록, input 은 값 대입과 함께 `setAttribute('value', …)`, textarea 는 `textContent` 와 `value` 속성을 함께 맞춘다(저장된 문서의 모양 근거, 실제 반영은 **미확인**).
- 금액은 `27,000` 처럼 쉼표 서식 글자를 `<p>` 에 쓰고 `input` 이벤트를 보낸다. 합계는 편집기 재계산 API 가 보이면(`dze` 가 들어간 window 전역의 `recalc`·`calculate` 계열 함수) 부르고, 없으면 앱이 계산한 값을 직접 쓴다. 어느 쪽이었는지는 완료 안내에 붙는다. `dzEditorCall` 이 보여도 호출 방식을 몰라 부르지 않는다(**미확인**: 재계산 API 의 이름·호출 방식, `<p>` 글자 변경을 편집기가 알아채는지).
- 위쪽 `div.topBtn` 의 `보관`(`fnAppDocSave("10")`)·`상신`(`div.topBtn.blueIco_check`)·삭제는 앱이 누르지 않는다. 채우기 스크립트에는 이 글자·클릭 호출이 없고 `draft.rs` 테스트가 검사한다.

### 첨부·예산

- 영수증은 채우기가 끝난 뒤 같은 창(기안 창 자체가 결재 작성 창)에 `attach.js` 로 넣는다(동아리와 같은 형식·크기 제한). 첨부 영역 `#uploadFile`·`.conBox` 가 이 양식에도 있는지는 **미확인**.
- 연간 예산은 양식 안의 외부(Apps Script) 링크로 확인하며 API 가 없다. 앱은 확인하지 않는다.

## 휴가 현황 API

「휴가 현황」 화면과 메뉴 바 잔여 연차가 쓰는 조회 API 두 개(`src-tauri/src/attendance/leave.rs`). 둘 다 `ORIGIN` 으로 POST 하며 기존 조회처럼 서명 헤더를 붙이고, 응답은 `resultCode`(0 이 성공)·`resultMsg`·`resultData` 형태다. 실제 그룹웨어 응답으로 확인했다.

### 1. 연차 현황 `/human/common/annualleave/getAnnualLeaveInfoOfEmployee`

요청: `{"coCd":회사코드,"empCd":사번,"startDate":"YYYYMMDD","endDate":"YYYYMMDD","startTm":"","endTm":""}`. 시작·종료일에 같은 기준일을 넣는다.

- 응답은 **기준일이 속한 휴가 연도**의 현황이다. 휴가 연도는 달력 연도가 아니라 입사일 기준이라 9/22~다음 해 9/21 처럼 걸친다(기준일이 연도 경계를 넘으면 다른 연도가 온다 — 이전 연도는 `시작일-1일`, 다음 연도는 `종료일+1일`을 기준일로 준다).
- 쓰는 필드(`resultData`): `applyStartDate`·`applyEndDate`(휴가 연도 `YYYYMMDD`), `totalCnt`(부여), `usedCnt`(사용), `unusedCnt`(잔여), `progressCnt`(결재 진행 중). 숫자는 실수(`11.0`)로 오지만 문자열이어도 읽도록 파싱한다.

### 2. 휴가 신청 내역 `/human/common/attendapplication/getApplicationDetails`

요청: `{"coCd":회사코드,"empCdList":[사번],"startDate":"YYYYMMDD","endDate":"YYYYMMDD","approStateList":["0","1","5"],"linkAtCdList":["1010","1110"]}`. 기간은 1번 응답의 휴가 연도 전체를 넣어 건수와 맞춘다. 미래(예정) 휴가도 들어온다.

- 응답 `resultData` 는 **하루 한 행**이다. 여러 날 신청은 같은 `appSq`(신청서 번호)를 공유하므로 `appSq` 로 묶고 `atDt` 의 최소·최대를 기간으로, `ycUseCnt`(1.0·0.5) 합을 일수로 쓴다.
- 쓰는 필드: `appSq`, `atDt`(해당 일), `linkAtCd`(`1010` 연차 / `1110` 복지휴가), `atCd`·`atCdNm`(종류: 1101 연차, 1102 오전반차, 1103 오후반차, 1012 장기근속휴가, 1013 생일휴가, 1014 건강검진, 1015 리프레쉬, 1016 단축(명절,연마지막날), 1017 포상휴가, 1018 Day Off), `ycUseCnt`, `approState`, `reportCancYn`.
- `approState`: `0` 진행중, `1` 결재완료, `2` 미상신, `4` 반려, `5` 임시보관. 화면에는 `0`(결재 진행 중 배지)과 `1`만 보이고 `2`·`4`·`5` 는 버린다.
- **상신취소**는 음수 `ycUseCnt` 행으로 따로 생기고(`cancellationApplication: true`, 양식 「…(상신취소)」), 취소된 **원본 행과 취소 행 모두 `reportCancYn` 이 `"Y"`** 다. 그래서 `reportCancYn == "Y"` 인 행을 전부 제외하면 취소된 신청이 사라진다.

### 복지휴가 잔여는 쓸 수 없다

회사가 복지휴가를 미리 부여하지 않아 복지휴가 잔여 조회 API 는 부여=사용·잔여 0 을 돌려준다. 그래서 호출하지 않고, 복지휴가는 2번 내역에서 종류별 사용 횟수·일수만 집계한다(결재 진행 중인 신청은 아직 쓴 것이 아니라 집계에서 뺀다).
