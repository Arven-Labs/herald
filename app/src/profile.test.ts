import { describe, expect, it } from "vitest";
import type { ProductProfile, Statement } from "./api";
import { profileTooLargeText } from "./profile";

const MAX = 1024 * 1024;
const TOO_LARGE = "perfil acima do teto de 1 MiB (1048576 bytes); reduza o texto";
const s = (text: string): Statement => ({ text, basis: "confirmed" });

function asciiProfile(): ProductProfile {
  return {
    identity: {
      product_name: s("a"),
      short_description: s("a"),
      detailed_description: s(""),
      product_category: s("a"),
    },
    problem_and_solution: {
      main_problem: s("a"),
      proposed_solution: s("a"),
      main_use_cases: [s("a")],
    },
    features: {
      main_features: [s("a")],
      secondary_features: [s("a")],
      most_marketable_features: [s("a")],
    },
    audience: {
      target_audience: s("a"),
      customer_profiles: [s("a")],
      user_pain_points: [s("a")],
    },
    positioning: {
      differentiators: [s("a")],
      evidenced_advantages: [s("a")],
      suggested_positioning: s("a"),
      marketing_angles: [s("a")],
    },
    marketing_recommendations: {
      advertising_approaches: [s("a")],
      content_themes: [s("a")],
      features_to_promote_first: [s("a")],
    },
  };
}

/** Perfil ASCII cujo JSON compacto tem exatamente `target` bytes. */
function profileWithBytes(fill: (bytes: number) => string, target: number): ProductProfile {
  const profile = asciiProfile();
  const base = JSON.stringify(profile).length;
  profile.identity.detailed_description.text = fill(target - base);
  return profile;
}

const ascii = (bytes: number) => "x".repeat(bytes);
const utf8 = (char: string, width: number) => (bytes: number) =>
  char.repeat(Math.floor(bytes / width)) + "x".repeat(bytes % width);

describe("profileTooLargeText", () => {
  it("aceita o perfil no teto exato e recusa um byte acima", () => {
    const noTeto = profileWithBytes(ascii, MAX);
    expect(JSON.stringify(noTeto).length).toBe(MAX);
    expect(profileTooLargeText(noTeto)).toBeNull();

    const acima = profileWithBytes(ascii, MAX + 1);
    expect(JSON.stringify(acima).length).toBe(MAX + 1);
    expect(profileTooLargeText(acima)).toBe(TOO_LARGE);
  });

  it.each([
    ["é", 2],
    ["€", 3],
    ["😀", 4],
  ])("conta bytes UTF-8 de %s, não unidades UTF-16", (char, width) => {
    const noTeto = profileWithBytes(utf8(char, width), MAX);
    // A premissa: em unidades UTF-16, o JSON está bem abaixo do teto em bytes.
    expect(JSON.stringify(noTeto).length).toBeLessThan(MAX);
    expect(profileTooLargeText(noTeto)).toBeNull();

    const acima = profileWithBytes(utf8(char, width), MAX + 1);
    expect(JSON.stringify(acima).length).toBeLessThan(MAX);
    expect(profileTooLargeText(acima)).toBe(TOO_LARGE);
  });
});
