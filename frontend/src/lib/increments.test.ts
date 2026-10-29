import { describe, expect, it } from "vitest";

import type { Increment } from "@/api/types";
import { cloneIncrement, jqlFor, nextName } from "./increments";

const inc25: Increment = {
  id: 7,
  name: "Increment 25",
  jql: 'project = PAY AND fixVersion = "Increment 25"',
  startDate: "2026-01-05",
  endDate: "2026-03-27",
  isActive: true,
};

describe("increment helpers", () => {
  it("numbers the next increment", () => {
    expect(nextName("Increment 25")).toBe("Increment 26");
    expect(nextName("PI 9")).toBe("PI 10");
    expect(nextName("2026 Q3")).toBe("2026 Q4");
    expect(nextName("Launch")).toBe("Launch (next)");
  });

  it("clones an increment into the next one", () => {
    expect(cloneIncrement(inc25)).toEqual({
      id: null,
      name: "Increment 26",
      jql: 'project = PAY AND fixVersion = "Increment 26"',
      startDate: "2026-03-28",
      endDate: "2026-06-17",
    });
  });

  it("reuses the latest JQL for a suggested increment", () => {
    expect(jqlFor("Increment 26", [inc25], [])).toBe('project = PAY AND fixVersion = "Increment 26"');
    expect(jqlFor("PI 1", [], ["PAY", "ORD"])).toBe('project in (PAY, ORD) AND fixVersion = "PI 1"');
  });
});
