import { describe, expect, it } from "vitest";
import globalCss from "../../styles/global.css?raw";

describe("client focus layout styles", () => {
  it("uses prototype-aligned min-height without fixed height or orbit", () => {
    expect(globalCss).toMatch(
      /\.client-focus-card,\s*\.client-side-console\s*\{[^}]*min-height:\s*510px[^}]*\}/s,
    );
    expect(globalCss).not.toMatch(
      /\.client-focus-card,\s*\.client-side-console\s*\{[^}]*height:\s*455px/s,
    );
    expect(globalCss).not.toMatch(/\.client-focus-card::after/s);
  });

  it("stretches naturally at wide widths without max-height clamp", () => {
    expect(globalCss).toMatch(
      /@media\s*\(min-width:\s*1100px\)[\s\S]*?\.client-focus-layout\s*\{[^}]*flex:\s*1 0 auto[^}]*\}/s,
    );
    expect(globalCss).not.toMatch(
      /@media\s*\(min-width:\s*1100px\)[\s\S]*?max-height:\s*620px/s,
    );
  });
});
