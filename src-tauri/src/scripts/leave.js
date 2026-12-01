  // 연차휴가신청서·복지휴가신청서 채우기 + 신청완료·결재상신 자동 클릭. 같은 근태신청서 화면(HPD0110)의
  // 양식 두 개를 함께 다룹니다.
  // params = {
  //   kind: '연차'|'오전반차'|'오후반차'|'장기근속휴가'|'리프레쉬 (2,4주년 조정대상자)'|'생일휴가'|'건강검진'|'포상휴가'|'단축(명절,연마지막날)'|'Day Off',
  //   code: 근태 코드(예 '1101'), kindRow: '휴가구분'|'근태구분', periodRow: '휴가기간'|'신청기간',
  //   timeMode: 'ALL'|'AM'|'PM'|null(연차휴가신청서·Day Off), from: 'YYYYMMDD', to: 'YYYYMMDD',
  //   reason: '', alreadySubmitted
  // }
  // 입력값을 확인한 뒤 신청완료를 한 번만 누르고, 결재상신 화면(이전단계·결재상신 버튼)이 뜨면 결재상신을
  // 한 번만 누릅니다. 결재 작성 창(새 창으로 열림)의 최종 상신은 누르지 않습니다.
  // alreadySubmitted 가 true 면(페이지가 다시 불러와진 경우) 채우기·신청완료를 다시 하지 않고 결재상신
  // 화면만 찾아 누릅니다. 신청완료를 두 번 누르면 연차·복지휴가 신청이 중복 생성되기 때문입니다.

  function leaveRow(label) {
    return rowByHeader(document, function(text) { return text === label; });
  }

  function kindButton() {
    var row = leaveRow(params.kindRow);
    return row && Array.prototype.find.call(row.querySelectorAll('button'), function(candidate) {
      return textOf(candidate) === params.kind;
    }) || null;
  }

  /**
   * 휴가구분·근태구분 버튼 그룹에 실제로 선택된 근태 코드를 React 상태에서 읽습니다(없으면 null).
   * 버튼 자신의 fiber props 에도 `value`(자신의 코드)가 항상 있고, 거기에는 `labelText` 도 함께 있어
   * 그룹의 선택값과 구분할 수 있습니다. 그래서 `labelText` 가 있는(=버튼 자신) fiber 는 건너뛰고,
   * `labelText` 없이 문자열 `value` 를 가진 첫 조상(그룹 컴포넌트)을 찾습니다. 못 찾으면 null입니다.
   * 버튼의 `focus` 클래스는 화면 표시일 뿐이라, 양식 초기화가 늦게 끝나 값이 지워져도 남아 있을 수 있습니다.
   * 그러면 신청완료 때 그룹웨어가 「근태 구분 값을 확인하여 주십시오」로 막습니다.
   */
  function selectedKindCode() {
    var button = kindButton();
    var fiber = button && findFiber(button, function(candidate) {
      var props = candidate.memoizedProps;
      return !!props && typeof props === 'object' &&
        Object.prototype.hasOwnProperty.call(props, 'value') && typeof props.value === 'string' &&
        !Object.prototype.hasOwnProperty.call(props, 'labelText');
    });
    return fiber ? fiber.memoizedProps.value : null;
  }

  function kindSelected() {
    return selectedKindCode() === params.code;
  }

  /** 휴가구분·근태구분을 누르고 근태 코드가 실제로 들어갈 때까지 기다립니다. */
  async function selectKind() {
    var button = kindButton();
    if (!button) throw new Error('「' + params.kind + '」 버튼을 찾을 수 없습니다');
    button.click();
    await waitUntil(kindSelected, 5000, params.kindRow + '이 선택되지 않았습니다');
    await waitForIdle(10000);
  }

  /** 시작/종료시간 행의 드롭다운 컴포넌트 fiber(`list`·`onChange`·`value` props)를 찾습니다(복지휴가만). */
  function timeDropdownFiber() {
    return fiberInRow(leaveRow('시작/종료시간'), function(candidate) {
      var props = candidate.memoizedProps;
      return !!props && Array.isArray(props.list) && typeof props.onChange === 'function';
    });
  }

  function timeSelected() {
    var fiber = timeDropdownFiber();
    return !!fiber && fiber.memoizedProps.value === params.timeMode;
  }

  /** 시작/종료시간을 params.timeMode 로 맞춥니다(복지휴가신청서, Day Off 는 timeMode 가 없어 건너뜁니다). */
  async function selectTime() {
    if (!params.timeMode || timeSelected()) return;
    var fiber = timeDropdownFiber();
    if (!fiber) throw new Error('시작/종료시간 선택 컴포넌트를 찾을 수 없습니다');
    fiber.memoizedProps.onChange({ value: params.timeMode });
    await waitUntil(timeSelected, 5000, '시작/종료시간이 반영되지 않았습니다');
    await waitForIdle(10000);
  }

  /** 근태신청서에 처음 들어가면 뜨는 「공지사항」 모달을 X 로 닫습니다. 없으면 그냥 넘어갑니다. */
  async function closeNotice() {
    var title = await waitUntil(function() {
      return Array.prototype.find.call(document.querySelectorAll('h1'), function(h1) {
        return isVisible(h1) && textOf(h1) === '공지사항';
      });
    }, 3000).catch(function() { return null; });
    if (!title) return;
    var box = title.parentElement && title.parentElement.parentElement;
    var close = box && box.querySelector('button');
    if (!close) throw new Error('공지사항 닫기 버튼을 찾을 수 없습니다');
    close.click();
    await waitUntil(function() { return !isVisible(title) || !document.contains(title); }, 3000, '공지사항이 닫히지 않았습니다');
  }

  /** 신청완료 전, 채운 값이 화면에 그대로 있는지 확인합니다. 문제가 있으면 이유를 돌려줍니다(없으면 null). */
  function fillProblem() {
    if (!kindSelected()) return params.kindRow + ' 선택이 확인되지 않았습니다';

    var periodRow = leaveRow(params.periodRow);
    var periodInputs = periodRow ? periodRow.querySelectorAll('input[class*="OBTDatePickerRebuild_inputYMD"]') : [];
    if (periodInputs.length < 2 || periodInputs[0].value !== displayDate(params.from) || periodInputs[1].value !== displayDate(params.to)) {
      return params.periodRow + '이 확인되지 않았습니다';
    }

    // 신청일수는 같은 행에서 날짜 입력 2개를 뺀 나머지(자동 계산, 읽기 전용) input입니다.
    var others = Array.prototype.filter.call(periodRow.querySelectorAll('input'), function(input) {
      return Array.prototype.indexOf.call(periodInputs, input) === -1;
    });
    if (!others.some(function(input) { return input.value && input.value.trim() !== ''; })) {
      return '신청일수가 비어 있습니다';
    }

    if (params.timeMode && !timeSelected()) return '시작/종료시간이 확인되지 않았습니다';

    var reasonRow = leaveRow('비고(사유)');
    var reasonInput = reasonRow && reasonRow.querySelector('input:not([disabled])');
    var reasonValue = reasonInput ? reasonInput.value : '';
    if (reasonValue !== params.reason) return '비고(사유)가 확인되지 않았습니다';

    return null;
  }

  /** 신청완료 뒤 두 번째 화면(결재상신 화면)인지 확인합니다. */
  function confirmationReady() {
    return !!buttonByText(document, '이전단계') && !!buttonByText(document, '결재상신');
  }

  /** 네이티브 alert·confirm 이 뜨면 누르지 않고 글자만 기억합니다(확인을 가정해 누르지 않음). */
  function interceptNativeDialogs() {
    if (window.__amaranthDialogRestore) return;
    var originalAlert = window.alert;
    var originalConfirm = window.confirm;
    window.alert = function(message) { window.__amaranthModalText = String(message); };
    window.confirm = function(message) { window.__amaranthModalText = String(message); return false; };
    window.__amaranthDialogRestore = function() {
      window.alert = originalAlert;
      window.confirm = originalConfirm;
      window.__amaranthDialogRestore = null;
    };
  }

  /** 가로챈 alert·confirm 을 원래대로 돌립니다. 이후 사용자가 직접 조작할 때는 그대로 뜹니다. */
  function restoreNativeDialogs() {
    if (window.__amaranthDialogRestore) window.__amaranthDialogRestore();
  }

  /** 결재상신 화면 대신 나타난, 예상 밖의 안내창 글자를 찾습니다(없으면 null). */
  function unexpectedModalText() {
    if (window.__amaranthModalText) return window.__amaranthModalText;
    var selectors = ['[role="alertdialog"]', '[role="dialog"]', '.dialog_data', '[class*="Modal"]', '[class*="modal"]'];
    for (var index = 0; index < selectors.length; index += 1) {
      var elements = document.querySelectorAll(selectors[index]);
      for (var i = 0; i < elements.length; i += 1) {
        if (isVisible(elements[i])) {
          var text = textOf(elements[i]);
          if (text) return text;
        }
      }
    }
    return null;
  }

  /** confirmationReady() 가 될 때까지 기다립니다. 그 전에 안내창이 보이면 그 글자로 즉시 멈춥니다. */
  function waitForConfirmationOrModal(timeoutMs) {
    return new Promise(function(resolve, reject) {
      var waited = 0;
      var interval = 200;
      var timer = setInterval(function() {
        if (confirmationReady()) {
          clearInterval(timer);
          resolve();
          return;
        }
        var modal = unexpectedModalText();
        if (modal) {
          clearInterval(timer);
          reject(new Error('예상치 못한 안내창이 떴습니다: ' + modal));
          return;
        }
        waited += interval;
        if (waited >= timeoutMs) {
          clearInterval(timer);
          reject(new Error('결재상신 화면이 제한 시간 안에 나타나지 않았습니다'));
        }
      }, interval);
    });
  }

  /** 신청완료 버튼을 한 번만 누릅니다(페이지 전역 플래그로 재진입을 막아 중복 신청을 막습니다). */
  function submitOnce() {
    if (window.__amaranthLeaveSubmitted) return;
    var button = buttonByText(document, '신청완료');
    if (!button) throw new Error('신청완료 버튼을 찾을 수 없습니다');
    window.__amaranthLeaveSubmitted = true;
    button.click();
  }

  /** 결재상신 버튼을 한 번만 누릅니다. */
  function approveOnce() {
    if (window.__amaranthLeaveApproved) return;
    var button = buttonByText(document, '결재상신');
    if (!button) throw new Error('결재상신 버튼을 찾을 수 없습니다');
    window.__amaranthLeaveApproved = true;
    button.click();
  }

  /** 결재상신을 누르고 완료를 알립니다(한 번만, approveOnce 가 재진입을 막습니다). */
  function approveStep() {
    return step('결재상신', function() {
      approveOnce();
      return { state: 'done', step: '결재상신', message: '결재 작성 창에서 내용을 확인하고 상신하세요' };
    });
  }

  /** 신청완료 → 결재상신 화면 대기 → 결재상신까지 진행합니다. */
  async function submitAndApprove() {
    interceptNativeDialogs();
    try {
      await step('신청완료', async function() {
        submitOnce();
        await waitForIdle(10000).catch(function() {});
      });
      await step('결재상신 대기', function() {
        return waitForConfirmationOrModal(20000).catch(function(error) {
          throw new Error('신청완료는 눌렀습니다. 그룹웨어 창에서 직접 이어서 진행하세요. (' + error.message + ')');
        });
      });
    } finally {
      restoreNativeDialogs();
    }
    return await approveStep();
  }

  var isReady = params.alreadySubmitted
    ? confirmationReady
    : function() { return !!leaveRow(params.kindRow); };

  runDraft(isReady, async function() {
    if (params.alreadySubmitted) {
      // 페이지가 다시 불러와졌습니다. 신청완료는 이미 눌렀다고 보고 결재상신 화면만 찾아 누릅니다.
      return await approveStep();
    }

    await step('공지사항 닫기', closeNotice);

    await step(params.kindRow, async function() {
      // 양식 초기 조회가 끝나기 전에 누르면 초기화가 값을 지울 수 있어 먼저 기다립니다.
      await waitForIdle(10000).catch(function() {});
      await selectKind();
    });

    await step(params.periodRow, async function() {
      var row = leaveRow(params.periodRow);
      var input = row && row.querySelector('input[class*="OBTDatePickerRebuild_inputYMD"]');
      if (!input) throw new Error(params.periodRow + ' 입력칸을 찾을 수 없습니다');
      setDateRange(input, params.from, params.to);
      await waitUntil(function() {
        var inputs = leaveRow(params.periodRow).querySelectorAll('input[class*="OBTDatePickerRebuild_inputYMD"]');
        return inputs.length >= 2 && inputs[0].value === displayDate(params.from) && inputs[1].value === displayDate(params.to);
      }, 5000, params.periodRow + '이 반영되지 않았습니다');
      await waitForIdle(10000);
    });

    if (params.timeMode) {
      await step('시작/종료시간', selectTime);
    }

    if (params.reason) {
      await step('비고(사유)', async function() {
        var row = leaveRow('비고(사유)');
        var input = row && row.querySelector('input:not([disabled])');
        if (!input) throw new Error('비고(사유) 입력칸을 찾을 수 없습니다');
        setValue(input, params.reason);
        await waitUntil(function() { return input.value === params.reason; }, 3000, '비고(사유)가 반영되지 않았습니다');
      });
    }

    await step('입력값 확인', async function() {
      await waitForIdle(10000).catch(function() {});
      // 기간 재계산 등으로 휴가구분·근태구분 값이나 시작/종료시간이 지워졌으면 한 번만 다시 맞춥니다.
      if (!kindSelected()) await selectKind();
      if (params.timeMode && !timeSelected()) await selectTime();
      var problem = fillProblem();
      if (problem) throw new Error(problem);
    });

    return await submitAndApprove();
  });
