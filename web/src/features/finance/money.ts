/**
 * Helper tiền tệ của màn Kế toán (M41) — tách khỏi component để test được mà
 * không cần render (mục 0.10: logic tách khỏi component và I/O).
 *
 * # Quy tắc cứng
 *
 * - Money là **i64 minor units** (VND exp 0, USD exp 2). Mọi phép tính ở đây là
 *   phép tính trên **chuỗi chữ số** hoặc BigInt — KHÔNG dùng float để tính tiền
 *   (agents.md mục 0, M41). `Intl.NumberFormat` chỉ được dùng để **hỏi ký tự
 *   phân nhóm/phần thập phân** của locale (dữ liệu locale, không phải số tiền).
 * - `rate_scaled` = tỷ giá × 10⁴ (26.000 VND/USD → 260.000.000): mọi tỷ giá
 *   đi qua đây đều là số nguyên, không bao giờ là `26.0` dạng float.
 */

/** Số chữ số thập phân theo tiền tệ — khớp backend (VND exp 0, USD exp 2). */
const CURRENCY_EXPONENTS: Record<string, number> = { VND: 0, USD: 2 };

/** Tiền lạ (backend mới hơn UI) rơi về 2 chữ số — an toàn hơn mất phần lẻ. */
export function currencyExponent(currency: string): number {
  return CURRENCY_EXPONENTS[currency.toUpperCase()] ?? 2;
}

/** Ký tự phân nhóm/phần thập phân của locale — chỉ hỏi locale, không tính tiền. */
function localeSymbols(locale: string | undefined): { group: string; decimal: string } {
  const parts = new Intl.NumberFormat(locale).formatToParts(1234567.89);
  const group = parts.find((part) => part.type === "group")?.value ?? ",";
  const decimal = parts.find((part) => part.type === "decimal")?.value ?? ".";
  return { group, decimal };
}

/** Chèn ký tự phân nhóm mỗi 3 chữ số của phần nguyên (chuỗi thuần). */
function groupDigits(digits: string, separator: string): string {
  let out = "";
  for (let i = 0; i < digits.length; i += 1) {
    if (i > 0 && (digits.length - i) % 3 === 0) out += separator;
    out += digits[i];
  }
  return out;
}

/**
 * Format số tiền minor units thành chuỗi hiển thị theo exponent của tiền tệ.
 *
 * Ví dụ: `formatMoney("VND", 1234567)` → "1.234.567" (locale vi),
 * `formatMoney("USD", -123456)` → "-1,234.56" (locale en). Số 0 → "0".
 */
export function formatMoney(currency: string, minor: number, locale?: string): string {
  const exp = currencyExponent(currency);
  const negative = minor < 0;
  // `minor` là số nguyên từ JSON (i64); giá trị thực tế của sổ sách ≪ 2⁵³ nên
  // String(Math.abs) không mất chữ số — phép tính tiền thật đi qua chuỗi ở
  // dưới, tuyệt đối không qua phép cộng/trừ float.
  const abs = String(Math.abs(minor));
  let intPart = abs;
  let fracPart = "";
  if (exp > 0) {
    const padded = abs.padStart(exp + 1, "0");
    intPart = padded.slice(0, padded.length - exp);
    fracPart = padded.slice(padded.length - exp);
  }
  const { group, decimal } = localeSymbols(locale);
  const sign = negative ? "-" : "";
  const grouped = groupDigits(intPart, group);
  return fracPart === "" ? `${sign}${grouped}` : `${sign}${grouped}${decimal}${fracPart}`;
}

/**
 * Đọc chuỗi có dấu phân nhóm ("1.234.567", "1,234,567") thành chữ số gộp.
 * Cấu trúc nhóm phải hợp lệ: nhóm đầu 1–3 chữ số, mọi nhóm sau đúng 3 —
 * "1.2.3" là lỗi gõ, không được đọc im lặng thành 123. Trả `null` khi sai.
 */
function parseGroupedDigits(text: string): string | null {
  const parts = text.split(/[.,]/);
  if (!parts.every((part) => /^\d+$/.test(part))) return null;
  // Không có dấu phân nhóm: số thuần, dài bao nhiêu cũng nhận.
  if (parts.length === 1) return parts[0];
  const [first, ...rest] = parts;
  if (first.length < 1 || first.length > 3) return null;
  if (!rest.every((part) => part.length === 3)) return null;
  return parts.join("");
}

/**
 * Parse chuỗi người dùng nhập thành minor units, trả `null` khi không đọc được.
 *
 * Heuristic phân tách (không phụ thuộc locale nhập):
 * - exp = 0 (VND): mọi dấu chấm/phẩy/khoảng trắng đều là phân nhóm → chữ số.
 * - exp > 0 (USD): nếu có cả "." và "," thì ký tự **cuối** là phần thập phân,
 *   ký tự kia là phân nhóm; nếu chỉ có một loại và xuất hiện đúng một lần với
 *   1..exp chữ số phía sau thì coi là phần thập phân, còn lại là phân nhóm.
 */
export function parseMoney(input: string, currency: string): number | null {
  const exp = currencyExponent(currency);
  let text = input.trim().replace(/[\s'\u00a0\u202f]/g, "");
  if (text === "" || text === "-") return null;

  let negative = false;
  if (text.startsWith("-")) {
    negative = true;
    text = text.slice(1);
  }
  if (text.startsWith("+")) text = text.slice(1);

  let intDigits: string;
  let fracDigits = "";
  if (exp === 0) {
    // Chỉ nguyên: mọi dấu chấm/phẩy là phân nhóm, phải theo cấu trúc nhóm 3 chữ số.
    const grouped = parseGroupedDigits(text);
    if (grouped === null) return null;
    intDigits = grouped;
  } else {
    const hasDot = text.includes(".");
    const hasComma = text.includes(",");
    let decimalSep: string | null = null;
    if (hasDot && hasComma) {
      decimalSep = text.lastIndexOf(".") > text.lastIndexOf(",") ? "." : ",";
    } else if (hasDot !== hasComma) {
      const sep = hasDot ? "." : ",";
      const occurrences = text.split(sep).length - 1;
      const after = text.slice(text.lastIndexOf(sep) + 1);
      // Một lần xuất hiện với 1..exp chữ số sau → phần thập phân; ngược lại là phân nhóm.
      if (occurrences === 1 && after.length >= 1 && after.length <= exp) decimalSep = sep;
    }
    if (decimalSep === null) {
      const grouped = parseGroupedDigits(text);
      if (grouped === null) return null;
      intDigits = grouped;
    } else {
      const index = text.lastIndexOf(decimalSep);
      const head = text.slice(0, index).replace(/[.,]/g, "");
      const tail = text.slice(index + 1);
      if (!/^\d*$/.test(head) || !/^\d+$/.test(tail)) return null;
      intDigits = head === "" ? "0" : head;
      fracDigits = tail.slice(0, exp).padEnd(exp, "0");
    }
  }

  if (intDigits === "" || !/^\d+$/.test(intDigits)) return null;
  // Giới hạn ~15 chữ số trước khi Number() — quá đó là dữ liệu sai, trả null
  // thay vì để Number im lặng mất chính xác.
  if (intDigits.length > 15) return null;
  const minor = Number(`${intDigits}${fracDigits}`);
  return Number.isSafeInteger(minor) ? (negative ? -minor : minor) : null;
}

/**
 * Parse chuỗi tỷ giá người dùng nhập ("26000", "26,000.5") thành `rate_scaled`
 * (× 10⁴). Nhận tối đa 4 chữ số phần lẻ — vượt là từ chối thay vì làm tròn im
 * lặng. Trả `null` khi không đọc được.
 */
export function parseRateScaled(input: string): number | null {
  let text = input.trim().replace(/[\s,'\u00a0\u202f]/g, "");
  if (text === "" || text === "-" || text === "+") return null;
  let negative = false;
  if (text.startsWith("-")) {
    negative = true;
    text = text.slice(1);
  } else if (text.startsWith("+")) {
    text = text.slice(1);
  }
  const dotIndex = text.lastIndexOf(".");
  let intDigits: string;
  let fracDigits = "";
  if (dotIndex === -1) {
    intDigits = text;
  } else {
    // Chỉ nhận MỘT dấu chấm phần thập phân (dấu phẩy đã bị bỏ ở trên).
    if (text.indexOf(".") !== dotIndex) return null;
    intDigits = text.slice(0, dotIndex);
    fracDigits = text.slice(dotIndex + 1);
  }
  if (!/^\d*$/.test(intDigits) || !/^\d*$/.test(fracDigits)) return null;
  if (intDigits === "" && fracDigits === "") return null;
  if (fracDigits.length > 4) return null;
  const scaled = Number(`${intDigits === "" ? "0" : intDigits}${fracDigits.padEnd(4, "0")}`);
  if (!Number.isSafeInteger(scaled)) return null;
  return negative ? -scaled : scaled;
}

/** Format `rate_scaled` (× 10⁴) thành chuỗi tỷ giá, bỏ số 0 lẻ cuối. */
export function formatRateScaled(rateScaled: number, locale?: string): string {
  const negative = rateScaled < 0;
  const abs = String(Math.abs(rateScaled)).padStart(5, "0");
  const intPart = abs.slice(0, abs.length - 4);
  const fracPart = abs.slice(abs.length - 4).replace(/0+$/, "");
  const { group, decimal } = localeSymbols(locale);
  const grouped = groupDigits(intPart, group);
  const sign = negative ? "-" : "";
  return fracPart === "" ? `${sign}${grouped}` : `${sign}${grouped}${decimal}${fracPart}`;
}

/**
 * Quy một dòng tiền ngoại tệ về VND minor: `amount_minor × rate_scaled / 10⁴`,
 * làm tròn nửa lên theo trị tuyệt đối (BigInt — không float). Chỉ dùng cho
 * **preview cân đối trên form**; server vẫn là nguồn sự thật của
 * `amount_base_minor`.
 */
export function amountBaseMinor(amountMinor: number, rateScaled: number): number {
  const product = BigInt(Math.trunc(amountMinor)) * BigInt(Math.trunc(rateScaled));
  const quotient = product / 10_000n;
  const remainder = product % 10_000n;
  if (remainder === 0n) return Number(quotient);
  // Làm tròn nửa lên theo trị tuyệt đối (away from zero).
  const sign = product < 0n ? -1n : 1n;
  const absRemainder = remainder < 0n ? -remainder : remainder;
  return Number(absRemainder >= 5_000n ? quotient + sign : quotient);
}

/** VAT ước tính cho form hóa đơn: `net_minor × pct / 100`, nửa lên (BigInt). */
export function vatMinor(netMinor: number, ratePct: number): number {
  const product = BigInt(Math.trunc(netMinor)) * BigInt(Math.trunc(ratePct));
  const quotient = product / 100n;
  const remainder = product % 100n;
  if (remainder === 0n) return Number(quotient);
  const sign = product < 0n ? -1n : 1n;
  const absRemainder = remainder < 0n ? -remainder : remainder;
  return Number(absRemainder >= 50n ? quotient + sign : quotient);
}
