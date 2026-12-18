  // 자기계발비(교육/도서) 기안 채우기. 결재 작성 창(UBAP001)이 기안 창 자체로 열립니다.
  // `params` = { title, items: [{ name, reason, link, amountText }], sumText }
  // 이 스크립트는 어떤 버튼도 누르지 않고 제목·표 입력칸의 값만 바꿉니다(금지 글자 검사는 draft.rs 테스트).
  // 본문 편집기(dzEditor)가 iframe 안에 있을 수도 있어 문서와 같은 출처 iframe 을 모두 찾아봅니다.

  var ITEM_NAME_SELECTOR = 'input.detail-input[name^="item_name_"]';

  /** 현재 문서와 같은 출처 iframe 의 문서들을 돌려줍니다(접근할 수 없는 iframe 은 건너뜁니다). */
  function editorDocuments() {
    var docs = [document];
    for (var index = 0; index < docs.length && docs.length < 20; index += 1) {
      var frames = docs[index].querySelectorAll('iframe');
      for (var frameIndex = 0; frameIndex < frames.length; frameIndex += 1) {
        try {
          var child = frames[frameIndex].contentDocument;
          if (child && docs.indexOf(child) < 0) docs.push(child);
        } catch (error) { /* 다른 출처 iframe 은 읽을 수 없어 건너뜁니다 */ }
      }
    }
    return docs;
  }

  function findAll(selector) {
    var found = [];
    editorDocuments().forEach(function(doc) {
      Array.prototype.forEach.call(doc.querySelectorAll(selector), function(element) { found.push(element); });
    });
    return found;
  }

  function titleInput() {
    return findAll('div.docTitleBox input')[0] || null;
  }

  /** 항목 행(교육명·도서명 입력칸이 있는 행)만 돌려줍니다. 합계 행은 들어가지 않습니다. */
  function itemRows(table) {
    return Array.prototype.filter.call(table.querySelectorAll('tbody > tr'), function(row) {
      return !row.classList.contains('sum-row') && !!row.querySelector(ITEM_NAME_SELECTOR);
    });
  }

  function detailTable(needed) {
    return findAll('table.detail-table').find(function(table) { return itemRows(table).length >= needed; }) || null;
  }

  /** 입력칸의 값을 바꾸고 input·change 이벤트를 보냅니다. 편집기가 값을 `value` 속성 그대로 읽으므로 속성도 맞춥니다. */
  function setField(element, value, withAttribute) {
    var view = element.ownerDocument.defaultView || window;
    var prototype = element.tagName === 'TEXTAREA' ? view.HTMLTextAreaElement.prototype : view.HTMLInputElement.prototype;
    var setter = Object.getOwnPropertyDescriptor(prototype, 'value').set;
    if (withAttribute && element.tagName === 'TEXTAREA') element.textContent = value;
    setter.call(element, value);
    if (withAttribute) element.setAttribute('value', value);
    element.dispatchEvent(new view.Event('input', { bubbles: true }));
    element.dispatchEvent(new view.Event('change', { bubbles: true }));
  }

  function sameText(actual, expected) {
    return String(actual).replace(/\r\n/g, '\n').trim() === String(expected).replace(/\r\n/g, '\n').trim();
  }

  /** 표 칸(<td>) 안의 글자 단락(<p>)을 찾습니다. */
  function cellParagraph(cell) {
    return cell ? cell.querySelector('p') || cell : null;
  }

  function amountCell(row) {
    return cellParagraph(row.querySelector('td[dze_format_separator]'));
  }

  function sumCell(table) {
    var row = table.querySelector('tbody > tr.sum-row');
    return cellParagraph(row && (row.querySelector('td[data-dze-formula]') || row.querySelector('td[dze_format_separator]')));
  }

  /** 편집 가능한 표 칸의 글자를 바꾸고 편집기가 변경을 알아채도록 input 이벤트를 보냅니다. */
  function setCellText(element, text) {
    var view = element.ownerDocument.defaultView || window;
    element.textContent = text;
    element.dispatchEvent(new view.Event('input', { bubbles: true }));
  }

  function cellText(element) {
    return element ? String(element.textContent || '').replace(/\s+/g, '').trim() : '';
  }

  /** 항목 한 줄의 입력값을 읽어 기대값과 다른 칸의 이름을 돌려줍니다. */
  function rowMismatches(row, item) {
    var bad = [];
    var name = row.querySelector(ITEM_NAME_SELECTOR);
    var reason = row.querySelector('textarea.detail-textarea[name^="reason_"]');
    var link = row.querySelector('input.detail-input[name^="link_publisher_"]');
    if (!name || !sameText(name.value, item.name)) bad.push('교육명·도서명');
    if (item.reason && (!reason || !sameText(reason.value, item.reason))) bad.push('신청 사유');
    if (item.link && (!link || !sameText(link.value, item.link))) bad.push('교육 링크·출판사');
    var amount = amountCell(row);
    if (!amount || cellText(amount) !== item.amountText) bad.push('금액');
    return bad;
  }

  /**
   * 편집기가 합계를 다시 계산하게 할 수 있는지 찾아봅니다. 호출 방식을 확인하지 못한 함수는 부르지 않고,
   * 이름만 보고 인자 없이 부를 수 있어 보이는 함수(recalc·calculate 계열)만 부릅니다.
   * 어떻게 했는지를 글로 돌려줍니다.
   */
  function tryRecalculate(table) {
    var notes = [];
    var called = false;
    editorDocuments().forEach(function(doc) {
      var view = doc.defaultView;
      if (!view) return;
      Object.keys(view).forEach(function(key) {
        if (called || !/dze/i.test(key)) return;
        var target;
        try { target = view[key]; } catch (error) { return; }
        if (!target || (typeof target !== 'object' && typeof target !== 'function')) return;
        Object.keys(target).forEach(function(method) {
          if (called || typeof target[method] !== 'function') return;
          if (!/^(recalc|recalculate|calculate|calc)(All|Formula|Formulas|Sum|Table)?$/i.test(method)) return;
          try {
            target[method]();
            called = true;
            notes.push(key + '.' + method + ' 호출');
          } catch (error) {
            notes.push(key + '.' + method + ' 호출 실패');
          }
        });
      });
    });
    var calls = findFiber(table, function(fiber) {
      return fiber.stateNode && typeof fiber.stateNode.dzEditorCall === 'function';
    });
    if (calls) notes.push('dzEditorCall 발견(호출 방식을 몰라 부르지 않음)');
    return notes;
  }

  function diagnostics() {
    return '주소 ' + String(location.hash).slice(0, 90) + ', 제목칸 ' + (titleInput() ? '있음' : '없음') +
      ', 본문 표 ' + (findAll('table.detail-table').length > 0 ? '있음' : '없음') +
      ', iframe ' + (editorDocuments().length - 1) + '개';
  }

  var startedAt = Date.now();
  var needed = params.items.length;

  // 제목칸·표가 보이면 바로, 아니면 일정 시간 뒤에도 진행해 아래 첫 단계에서 이유와 함께 멈춥니다.
  runDraft(function() {
    return (!!titleInput() && !!detailTable(needed)) || Date.now() - startedAt > 25000;
  }, async function() {
    var table = await step('편집기 찾기', async function() {
      var found = await waitUntil(function() {
        return titleInput() && detailTable(needed);
      }, 3000).catch(function() { return null; });
      if (!found) {
        throw new Error('결재 작성 창에서 제목칸이나 본문 표를 찾지 못했습니다(' + diagnostics() + ')');
      }
      return found;
    });

    await step('제목', async function() {
      var input = titleInput();
      setField(input, params.title, false);
      await waitUntil(function() { return input.value === params.title; }, 3000, '제목이 반영되지 않았습니다');
    });

    var rows = itemRows(table);
    for (var index = 0; index < params.items.length; index += 1) {
      var item = params.items[index];
      var row = rows[index];
      await step('항목 ' + (index + 1), async function() {
        setField(row.querySelector(ITEM_NAME_SELECTOR), item.name, true);
        var reason = row.querySelector('textarea.detail-textarea[name^="reason_"]');
        if (item.reason) {
          if (!reason) throw new Error('신청 사유 입력칸을 찾을 수 없습니다');
          setField(reason, item.reason, true);
        }
        var link = row.querySelector('input.detail-input[name^="link_publisher_"]');
        if (item.link) {
          if (!link) throw new Error('교육 링크·출판사 입력칸을 찾을 수 없습니다');
          setField(link, item.link, true);
        }
        var amount = amountCell(row);
        if (!amount) throw new Error('금액 칸을 찾을 수 없습니다');
        setCellText(amount, item.amountText);
        await waitUntil(function() { return rowMismatches(row, item).length === 0; }, 3000).catch(function() {
          throw new Error('입력한 값이 반영되지 않았습니다: ' + rowMismatches(row, item).join(', '));
        });
      });
      await sleep(80);
    }

    var notes = await step('합계', async function() {
      var cell = sumCell(table);
      if (!cell) throw new Error('합계 칸을 찾을 수 없습니다');
      setCellText(cell, params.sumText);
      var result = tryRecalculate(table);
      await sleep(400);
      // 편집기가 다시 계산해 값을 바꿨다면(자릿수 쉼표 등) 계산해 둔 값으로 되돌립니다.
      if (cellText(cell) !== params.sumText) setCellText(cell, params.sumText);
      await waitUntil(function() { return cellText(cell) === params.sumText; }, 3000, '합계가 반영되지 않았습니다');
      result.unshift(result.length === 0 ? '편집기 재계산 방법을 찾지 못해 합계를 앱이 직접 입력' : '합계를 직접 입력');
      return result;
    });

    await step('입력 확인', async function() {
      await sleep(600);
      var problems = [];
      if (titleInput().value !== params.title) problems.push('제목');
      itemRows(detailTable(needed) || table).slice(0, params.items.length).forEach(function(current, position) {
        var bad = rowMismatches(current, params.items[position]);
        if (bad.length > 0) problems.push('항목 ' + (position + 1) + '(' + bad.join(', ') + ')');
      });
      var cell = sumCell(detailTable(needed) || table);
      if (!cell || cellText(cell) !== params.sumText) problems.push('합계');
      if (problems.length > 0) throw new Error('입력 뒤 값이 바뀌었습니다: ' + problems.join(', '));
    });

    return { state: 'done', step: '', message: notes.join(' · ') };
  });
