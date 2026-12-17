import { describe, expect, it } from "vitest";

import {
  amountBaseMinor,
  currencyExponent,
  formatMoney,
  formatRateScaled,
  parseMoney,
  parseRateScaled,
  vatMinor,
} from "./money";

/**
 * Helper tiền tệ màn Kế toán (M41): mọi phép tính phải đi qua chuỗi/BigInt —
 * KHÔNG float. Test khoá hành vi: VND exp 0, USD exp 2, số âm, số 0, tỷ giá ×10⁴.
 */
describe("finance/money", () => {
  it("VND exp 0, USD exp 2, tiền lạ rơi về 2", () => {
    expect(currencyExponent("VND")).toBe(0);
    expect(currencyExponent("vnd")).toBe(0);
    expect(currencyExponent("USD")).toBe(2);
    expect(currencyExponent("EUR")).toBe(2);
  });

  it("formatMoney VND không bao giờ có phần lẻ", () => {
    expect(formatMoney("VND", 1234567, "vi-VN")).toBe("1.234.567");
    expect(formatMoney("VND", 0, "vi-VN")).toBe("0");
    expect(formatMoney("VND", -9500000, "vi-VN")).toBe("-9.500.000");
    expect(formatMoney("VND", 42, "en-US")).toBe("42");
  });

  it("formatMoney USD 2 chữ số, số âm và số 0", () => {
    expect(formatMoney("USD", 123456, "en-US")).toBe("1,234.56");
    expect(formatMoney("USD", -123456, "en-US")).toBe("-1,234.56");
    expect(formatMoney("USD", 0, "en-US")).toBe("0.00");
    expect(formatMoney("USD", 5, "en-US")).toBe("0.05");
    expect(formatMoney("USD", 123456, "vi-VN")).toBe("1.234,56");
  });

  it("parseMoney VND bỏ dấu phân nhóm, từ chối rác", () => {
    expect(parseMoney("1.234.567", "VND")).toBe(1234567);
    expect(parseMoney("1,234,567", "VND")).toBe(1234567);
    expect(parseMoney("1234567", "VND")).toBe(1234567);
    expect(parseMoney(" 1 500 000 ", "VND")).toBe(1500000);
    expect(parseMoney("0", "VND")).toBe(0);
    expect(parseMoney("-2.000.000", "VND")).toBe(-2000000);
    expect(parseMoney("abc", "VND")).toBeNull();
    expect(parseMoney("", "VND")).toBeNull();
    expect(parseMoney("12a3", "VND")).toBeNull();
  });

  it("parseMoney USD: dấu cuối là phần thập phân", () => {
    expect(parseMoney("1,234.56", "USD")).toBe(123456);
    expect(parseMoney("1.234,56", "USD")).toBe(123456);
    expect(parseMoney("1234.5", "USD")).toBe(123450);
    expect(parseMoney("1.500", "USD")).toBe(1500); // một dấu + 3 chữ số (≠ exp) → phân nhóm
    expect(parseMoney("-1,234.56", "USD")).toBe(-123456);
    expect(parseMoney("0.00", "USD")).toBe(0);
    expect(parseMoney("1.2.3", "USD")).toBeNull();
    expect(parseMoney("1,23", "USD")).toBe(123); // một dấu + đúng exp chữ số → phần thập phân (kiểu vi)
  });

  it("parseRateScaled: 26.000 VND/USD → 260.000.000", () => {
    expect(parseRateScaled("26000")).toBe(260000000);
    expect(parseRateScaled("26,000.5")).toBe(260005000);
    expect(parseRateScaled("26000.1234")).toBe(260001234);
    expect(parseRateScaled("0")).toBe(0);
    expect(parseRateScaled("26000.12345")).toBeNull(); // > 4 chữ số lẻ → từ chối
    expect(parseRateScaled("abc")).toBeNull();
    expect(parseRateScaled("")).toBeNull();
  });

  it("formatRateScaled đi tròn khớp parseRateScaled", () => {
    expect(formatRateScaled(260000000, "en-US")).toBe("26,000");
    expect(formatRateScaled(260005000, "en-US")).toBe("26,000.5");
    expect(formatRateScaled(260001234, "en-US")).toBe("26,000.1234");
    expect(formatRateScaled(10000, "en-US")).toBe("1");
    expect(formatRateScaled(0, "en-US")).toBe("0");
  });

  it("amountBaseMinor quy VND bằng BigInt, nửa lên away-from-zero", () => {
    // 1 USD (100 minor) × 26.000 = 26.000 VND
    expect(amountBaseMinor(100, 260000000)).toBe(2600000);
    // VND → VND (rate 1.0): giữ nguyên
    expect(amountBaseMinor(12345, 10000)).toBe(12345);
    // Tính tay: 1 minor × 12345 / 10⁴ = 1.2345 → phần nguyên 1, dư 2345 < 5000 → 1
    expect(amountBaseMinor(1, 12345)).toBe(1);
    expect(amountBaseMinor(1, 15000)).toBe(2); // 1.5 → 2 (nửa lên)
    expect(amountBaseMinor(-1, 15000)).toBe(-2); // âm: away from zero
    expect(amountBaseMinor(0, 260000000)).toBe(0);
  });

  it("vatMinor tính 8% và 10% không float", () => {
    expect(vatMinor(1000000, 10)).toBe(100000);
    expect(vatMinor(1000000, 8)).toBe(80000);
    expect(vatMinor(999999, 10)).toBe(100000); // 99999.9 → 100000 (nửa lên)
    expect(vatMinor(1000000, 0)).toBe(0);
  });
});
