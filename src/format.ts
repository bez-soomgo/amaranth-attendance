/** 분을 "N시간 M분" 형식으로 보여줍니다(0이어도 "0시간 M분"처럼 시간을 생략하지 않습니다). */
export function formatKorean(minutes: number): string {
  const sign = minutes < 0 ? "−" : "";
  const absolute = Math.abs(minutes);
  return `${sign}${Math.floor(absolute / 60)}시간 ${absolute % 60}분`;
}

/** 분을 짧게 보여줍니다. 시간이 0이면 "45분"처럼 생략합니다(메뉴 바 제목·팝오버 요약에 씁니다). */
export function formatDurationKorean(minutes: number): string {
  const sign = minutes < 0 ? "−" : "";
  const absolute = Math.abs(minutes);
  const hours = Math.floor(absolute / 60);
  const rest = absolute % 60;
  if (hours <= 0) return `${sign}${rest}분`;
  if (rest === 0) return `${sign}${hours}시간`;
  return `${sign}${hours}시간 ${rest}분`;
}

/** 일수를 "11일", "0.5일"처럼 보여 줍니다. */
export function formatDays(days: number): string {
  return `${Number.isInteger(days) ? days : Number(days.toFixed(2))}일`;
}
