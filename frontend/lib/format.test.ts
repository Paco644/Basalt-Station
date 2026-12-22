import { describe, expect, it } from "vitest";
import { fitLevel, formatBytes, formatCount } from "./format";

describe("formatCount", () => {
  it("passes small numbers through", () => {
    expect(formatCount(0)).toBe("0");
    expect(formatCount(999)).toBe("999");
  });
  it("compacts thousands and millions", () => {
    expect(formatCount(1000)).toBe("1.0k");
    expect(formatCount(12_400)).toBe("12.4k");
    expect(formatCount(1_000_000)).toBe("1.0M");
    expect(formatCount(2_500_000)).toBe("2.5M");
  });
});

describe("formatBytes", () => {
  it("reports unknown for 0 / falsy", () => {
    expect(formatBytes(0)).toBe("unknown size");
  });
  it("uses KiB below 1 MiB, MiB below 1 GiB, GiB above", () => {
    expect(formatBytes(512 * 1024)).toBe("512 KiB");
    expect(formatBytes(42 * 1024 * 1024)).toBe("42 MiB");
    expect(formatBytes(3 * 1024 ** 3)).toBe("3.0 GiB");
    expect(formatBytes(1.5 * 1024 ** 3)).toBe("1.5 GiB");
  });
});

describe("fitLevel", () => {
  it("returns null when capacity or size is unknown", () => {
    expect(fitLevel(100, null)).toBeNull();
    expect(fitLevel(null, 1000)).toBeNull();
    expect(fitLevel(undefined, 1000)).toBeNull();
  });
  it("recommended at or below 70% of capacity, works up to 100%", () => {
    expect(fitLevel(700, 1000)).toBe("recommended");
    expect(fitLevel(701, 1000)).toBe("works");
    expect(fitLevel(1000, 1000)).toBe("works");
  });
  it("too_big above capacity", () => {
    expect(fitLevel(1001, 1000)).toBe("too_big");
  });
});
