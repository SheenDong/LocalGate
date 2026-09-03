import { describe, expect, it } from "vitest";
import {
  effectiveProviderAddress,
  protocolsAffectedByBaseUrl,
  protocolsInvalidatedByChange,
} from "./providerAddress";

describe("供应商地址继承", () => {
  it("协议覆盖优先，空值继承公共地址", () => {
    expect(effectiveProviderAddress("https://common.example.com", "")).toBe(
      "https://common.example.com",
    );
    expect(
      effectiveProviderAddress(
        "https://common.example.com",
        "https://openai.example.com",
      ),
    ).toBe("https://openai.example.com");
    expect(
      protocolsAffectedByBaseUrl({
        OpenAi: "",
        Anthropic: "https://anthropic.example.com",
      }),
    ).toEqual(["OpenAi"]);
  });

  it.each([
    [
      "公共地址" as const,
      { OpenAi: "", Anthropic: "https://anthropic.example.com" },
      ["OpenAi"],
    ],
    [
      "完整 URL" as const,
      {
        OpenAi: "https://openai.example.com",
        Anthropic: "https://anthropic.example.com",
      },
      ["OpenAi", "Anthropic"],
    ],
    [
      "OpenAI 覆盖地址" as const,
      {
        OpenAi: "https://openai.example.com",
        Anthropic: "https://anthropic.example.com",
      },
      ["OpenAi"],
    ],
  ])("修改%s时只关闭受影响且已启用的协议", (field, overrides, expected) => {
    expect(
      protocolsInvalidatedByChange(field, overrides, ["OpenAi", "Anthropic"]),
    ).toEqual(expected);
  });
});
