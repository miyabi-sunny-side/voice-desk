import { describe, expect, it } from "vitest";

import type { Info, JobRecord, Voice } from "./api";
import {
  buildFamilyTabs,
  buildJobPayload,
  createFamilyDraft,
  jobMatchesFamily,
  modelFamilyOf,
  parseFamilyQuery,
  parseMioLlm,
  pickInitialFamily,
  reconcileFamilyModels,
  reconcileVoiceSelection,
  toggleModelSelection,
  validateFamilyDraft,
  voiceFamilyOf,
} from "./workbench";

const FULL_INFO: Info = {
  engines: [
    {
      id: "irodori",
      label: "Irodori-TTS",
      available: true,
      models: [
        {
          id: "Aratako/Irodori-TTS-v4.1-Small",
          label: "標準",
          v5: false,
        },
        {
          id: "Aratako/Irodori-TTS-v5-Small",
          label: "v5（標準）",
          v5: true,
        },
        {
          id: "Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
          label: "v5（省メモリ・INT8）",
          v5: true,
        },
        {
          id: "phasefield-audio/Irodori-TTS-v4.1-Anime",
          label: "Anime",
          v5: false,
        },
      ],
      default_model: "Aratako/Irodori-TTS-v4.1-Small",
      capabilities: {
        voice_design: true,
        reference_clone: true,
        v5: true,
        voice_style_split: true,
        tags: true,
      },
      presets: [],
      builtin_presets: [],
      custom_presets: [],
      error: null,
    },
    {
      id: "mio-tts",
      label: "MioTTS",
      available: true,
      models: [{ id: "MioTTS-1.2B-Q8_0.gguf", label: "1.2B", v5: false }],
      default_model: "MioTTS-1.2B-Q8_0.gguf",
      capabilities: { presets: true, reference_clone: true },
      presets: ["jp_female", "jp_male"],
      builtin_presets: ["jp_female", "jp_male"],
      custom_presets: [],
      error: null,
    },
  ],
  models: [],
  modes: [],
  devices: ["cuda"],
  precisions: {},
  max_candidates: 32,
  v5_supported: true,
  emoji_groups: [],
  v5_tag_groups: [],
};

function makeJob(
  id: string,
  takes: { engine: string; model: string }[],
  voiceId: number | null = null,
): JobRecord {
  return {
    id,
    label_id: "default",
    created_at: "",
    text: "テスト",
    voice_id: voiceId,
    character: null,
    mode: "design",
    caption: "",
    reference_ids: [],
    source_generation_id: null,
    dictionary_enabled: true,
    speed: 1,
    silence: 0,
    base_params: {},
    adopted_take_id: null,
    takes: takes.map((t, idx) => ({
      id: `${id}-t${idx}`,
      job_id: id,
      position: idx,
      created_at: "",
      engine: t.engine,
      model: t.model,
      preset_id: "",
      seed: null,
      params: {},
      status: "done",
      error: "",
      generation_id: null,
      audio_url: null,
      favorite: false,
    })),
  };
}

describe("model family classification and tabs", () => {
  it("classifies models and voices into irodori-v5, irodori-v4, and mio-tts", () => {
    expect(modelFamilyOf("irodori", "Aratako/Irodori-TTS-v5-Small")).toBe(
      "irodori-v5",
    );
    expect(
      modelFamilyOf("irodori", "Aratako/Irodori-TTS-v4.1-Small", false),
    ).toBe("irodori-v4");
    expect(modelFamilyOf("mio-tts", "MioTTS-1.2B-Q8_0.gguf")).toBe("mio-tts");
    expect(
      voiceFamilyOf({
        engine: "irodori",
        model: "Aratako/Irodori-TTS-v5-Small",
      }),
    ).toBe("irodori-v5");
    expect(
      voiceFamilyOf({
        engine: "mio-tts",
        model: "MioTTS-1.2B-Q8_0.gguf",
      }),
    ).toBe("mio-tts");
  });

  it("builds separate family tabs with only their own models", () => {
    const tabs = buildFamilyTabs(FULL_INFO);
    expect(tabs.map((t) => t.id)).toEqual([
      "irodori-v5",
      "irodori-v4",
      "mio-tts",
    ]);
    expect(tabs[0].models.map((m) => m.id)).toEqual([
      "Aratako/Irodori-TTS-v5-Small",
      "Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
    ]);
    expect(tabs[1].models.map((m) => m.id)).toEqual([
      "Aratako/Irodori-TTS-v4.1-Small",
      "phasefield-audio/Irodori-TTS-v4.1-Anime",
    ]);
    expect(tabs[2].models.map((m) => m.id)).toEqual(["MioTTS-1.2B-Q8_0.gguf"]);
  });

  it("hides the v5 tab when v5 is unsupported and no v5 jobs exist", () => {
    const v4Only: Info = {
      ...FULL_INFO,
      v5_supported: false,
      engines: [
        {
          ...FULL_INFO.engines![0],
          models: [
            {
              id: "Aratako/Irodori-TTS-v4.1-Small",
              label: "標準",
              v5: false,
            },
          ],
        },
        FULL_INFO.engines![1],
      ],
    };
    const tabs = buildFamilyTabs(v4Only);
    expect(tabs.map((t) => t.id)).toEqual(["irodori-v4", "mio-tts"]);
  });

  it("matches jobs per family including legacy mixed-family jobs", () => {
    const v5Job = makeJob("j1", [
      { engine: "irodori", model: "Aratako/Irodori-TTS-v5-Small" },
    ]);
    const mixedJob = makeJob("j2", [
      { engine: "irodori", model: "Aratako/Irodori-TTS-v4.1-Small" },
      { engine: "mio-tts", model: "MioTTS-1.2B-Q8_0.gguf" },
    ]);
    expect(jobMatchesFamily(v5Job, "irodori-v5")).toBe(true);
    expect(jobMatchesFamily(v5Job, "irodori-v4")).toBe(false);
    expect(jobMatchesFamily(mixedJob, "irodori-v4")).toBe(true);
    expect(jobMatchesFamily(mixedJob, "mio-tts")).toBe(true);
    expect(jobMatchesFamily(mixedJob, "irodori-v5")).toBe(false);
  });

  it("parses family query parameter and picks valid initial family", () => {
    const tabs = buildFamilyTabs(FULL_INFO);
    expect(parseFamilyQuery("?family=mio-tts")).toBe("mio-tts");
    expect(parseFamilyQuery("?family=unknown")).toBeNull();
    expect(pickInitialFamily(tabs, "irodori-v4")).toBe("irodori-v4");
    expect(pickInitialFamily(tabs, null)).toBe("irodori-v5");
  });
});

describe("checkbox and model selection reconciliation", () => {
  it("initializes with the first available model once and never re-checks after user clears all", () => {
    const tabs = buildFamilyTabs(FULL_INFO);
    const v5Models = tabs[0].models;
    const draft = createFamilyDraft();

    const init = reconcileFamilyModels(draft, v5Models);
    expect(init.modelsInitialized).toBe(true);
    expect(init.selectedModels).toEqual([
      "irodori::Aratako/Irodori-TTS-v5-Small",
    ]);

    const allowed = new Set(v5Models.map((m) => m.key));
    const cleared = toggleModelSelection(
      init.selectedModels,
      "irodori::Aratako/Irodori-TTS-v5-Small",
      false,
      allowed,
    );
    expect(cleared).toEqual([]);

    // Reconciling after user explicitly cleared selection must keep it empty.
    const afterClear = reconcileFamilyModels(
      { ...draft, selectedModels: cleared, modelsInitialized: true },
      v5Models,
    );
    expect(afterClear.selectedModels).toEqual([]);
    expect(afterClear.modelsInitialized).toBe(true);
  });

  it("allows selecting multiple models within the same family and ignores unavailable models", () => {
    const allowed = new Set([
      "irodori::Aratako/Irodori-TTS-v5-Small",
      "irodori::Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
    ]);
    let selected = toggleModelSelection(
      [],
      "irodori::Aratako/Irodori-TTS-v5-Small",
      true,
      allowed,
    );
    selected = toggleModelSelection(
      selected,
      "irodori::Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
      true,
      allowed,
    );
    selected = toggleModelSelection(
      selected,
      "mio-tts::unavailable",
      true,
      allowed,
    );
    expect(selected).toEqual([
      "irodori::Aratako/Irodori-TTS-v5-Small",
      "irodori::Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
    ]);
    selected = toggleModelSelection(
      selected,
      "irodori::Aratako/Irodori-TTS-v5-Small",
      false,
      allowed,
    );
    expect(selected).toEqual([
      "irodori::Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
    ]);
  });
});

describe("validation and payload construction", () => {
  const tabs = buildFamilyTabs(FULL_INFO);
  const v5Tab = tabs[0];
  const v4Tab = tabs[1];
  const mioTab = tabs[2];

  const v5Voice: Voice = {
    id: 7,
    created_at: "",
    name: "案内役v5",
    engine: "irodori",
    model: "Aratako/Irodori-TTS-v5-Small",
    caption: "落ち着いた話し方",
    preset_id: "",
    engine_params: {},
    source_generation_id: null,
    revision: 1,
    audio_url: "/media/v7.wav",
  };

  it("blocks submit with a clear message when zero models are selected and no voice is chosen", () => {
    const draft = {
      ...createFamilyDraft(),
      text: "こんにちは",
      selectedModels: [],
      modelsInitialized: true,
    };
    expect(validateFamilyDraft("irodori-v5", draft, v5Tab, null)).toEqual({
      canSubmit: false,
      reason: "モデルを 1 つ以上選択してください。",
    });
  });

  it("blocks submit for clone/both modes when no reference audio is selected", () => {
    const draft = {
      ...createFamilyDraft(),
      text: "こんにちは",
      mode: "clone" as const,
      selectedModels: ["irodori::Aratako/Irodori-TTS-v5-Small"],
      modelsInitialized: true,
      referenceId: "",
    };
    expect(validateFamilyDraft("irodori-v5", draft, v5Tab, null)).toEqual({
      canSubmit: false,
      reason: "この方式では参照音声を選択してください。",
    });
  });

  it("strips stale reference_ids in v5 design mode so voice_caption never conflicts with reference_audio", () => {
    const draft = {
      ...createFamilyDraft(),
      text: "[soft breathy giggle]おはよう",
      mode: "design" as const,
      voiceCaption: "温かみのある女性の声",
      styleCaption: "明るく元気に",
      referenceId: "99", // stale selection from earlier clone mode
      selectedModels: ["irodori::Aratako/Irodori-TTS-v5-Small"],
      modelsInitialized: true,
    };
    const payload = buildJobPayload({
      family: "irodori-v5",
      labelId: "default",
      draft,
      selectedVoice: null,
    });
    expect(payload.reference_ids).toEqual([]);
    expect(payload.voice_caption).toBe("温かみのある女性の声");
    expect(payload.style_caption).toBe("明るく元気に");
    expect(payload.targets).toEqual([
      {
        engine: "irodori",
        model: "Aratako/Irodori-TTS-v5-Small",
        count: 1,
      },
    ]);
  });

  it("defers engine/model selection to the chosen voice without leaking checkbox targets", () => {
    const draft = {
      ...createFamilyDraft(),
      text: "<whisper>内緒だよ</whisper>",
      voiceId: String(v5Voice.id),
      voiceCaption: "古い声質",
      styleCaption: "ささやくように",
      referenceId: "42",
      count: 3,
      selectedModels: [
        "irodori::Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
      ],
      modelsInitialized: true,
    };
    expect(validateFamilyDraft("irodori-v5", draft, v5Tab, v5Voice)).toEqual({
      canSubmit: true,
      reason: "",
    });
    const payload = buildJobPayload({
      family: "irodori-v5",
      labelId: "ep1",
      draft,
      selectedVoice: v5Voice,
    });
    expect(payload.voice_id).toBe(7);
    expect(payload.targets).toEqual([]);
    expect(payload.count).toBe(3);
    expect(payload.reference_ids).toEqual([]);
    expect(payload.voice_caption).toBe("");
    expect(payload.style_caption).toBe("ささやくように");
    expect(payload.caption).toBeUndefined();
  });

  it("keeps v4 payload clean without v5 fields", () => {
    const draft = {
      ...createFamilyDraft(),
      text: "こんにちは😊",
      mode: "design" as const,
      caption: "明るい声",
      referenceId: "12",
      selectedModels: ["irodori::Aratako/Irodori-TTS-v4.1-Small"],
      modelsInitialized: true,
    };
    expect(validateFamilyDraft("irodori-v4", draft, v4Tab, null)).toEqual({
      canSubmit: true,
      reason: "",
    });
    const payload = buildJobPayload({
      family: "irodori-v4",
      labelId: "default",
      draft,
      selectedVoice: null,
    });
    expect(payload.caption).toBe("明るい声");
    expect(payload.reference_ids).toEqual([]);
    expect(payload.voice_caption).toBeUndefined();
    expect(payload.style_caption).toBeUndefined();
    expect(payload.cfg_scale_voice).toBeUndefined();
  });

  it("builds MioTTS payload with preset or reference and LLM parameters", () => {
    const draft = {
      ...createFamilyDraft("jp_female"),
      text: "テスト発話",
      presetId: "jp_male",
      referenceId: "",
      temperature: "0.7",
      topP: "0.9",
      selectedModels: ["mio-tts::MioTTS-1.2B-Q8_0.gguf"],
      modelsInitialized: true,
    };
    expect(validateFamilyDraft("mio-tts", draft, mioTab, null)).toEqual({
      canSubmit: true,
      reason: "",
    });
    const payload = buildJobPayload({
      family: "mio-tts",
      labelId: "default",
      draft,
      selectedVoice: null,
    });
    expect(payload.reference_ids).toEqual([]);
    expect(payload.targets).toEqual([
      {
        engine: "mio-tts",
        model: "MioTTS-1.2B-Q8_0.gguf",
        count: 1,
        preset_id: "jp_male",
        llm: { temperature: 0.7, top_p: 0.9 },
      },
    ]);

    const withRef = buildJobPayload({
      family: "mio-tts",
      labelId: "default",
      draft: { ...draft, referenceId: "5" },
      selectedVoice: null,
    });
    expect(withRef.reference_ids).toEqual([5]);
    expect(withRef.targets).toEqual([
      {
        engine: "mio-tts",
        model: "MioTTS-1.2B-Q8_0.gguf",
        count: 1,
        llm: { temperature: 0.7, top_p: 0.9 },
      },
    ]);
  });

  it("omits MioTTS llm when temperature and topP are blank and does not coerce empty strings to 0", () => {
    expect(parseMioLlm("", "")).toBeUndefined();
    expect(parseMioLlm("   ", "abc")).toBeUndefined();
    expect(parseMioLlm("0.8", "")).toEqual({
      temperature: 0.8,
      top_p: undefined,
    });

    const payload = buildJobPayload({
      family: "mio-tts",
      labelId: "default",
      draft: {
        ...createFamilyDraft(),
        text: "テスト",
        temperature: "",
        topP: "",
        selectedModels: ["mio-tts::MioTTS-1.2B-Q8_0.gguf"],
        modelsInitialized: true,
      },
      selectedVoice: null,
    });
    expect(payload.targets).toEqual([
      {
        engine: "mio-tts",
        model: "MioTTS-1.2B-Q8_0.gguf",
        count: 1,
        preset_id: "jp_female",
      },
    ]);
  });

  it("clears style_caption in v5 clone and auto modes while preserving it in both mode", () => {
    const base = {
      ...createFamilyDraft(),
      text: "テスト",
      styleCaption: "怒鳴るように",
      referenceId: "10",
      selectedModels: ["irodori::Aratako/Irodori-TTS-v5-Small"],
      modelsInitialized: true,
    };
    expect(
      buildJobPayload({
        family: "irodori-v5",
        labelId: "default",
        draft: { ...base, mode: "clone" },
        selectedVoice: null,
      }).style_caption,
    ).toBe("");
    expect(
      buildJobPayload({
        family: "irodori-v5",
        labelId: "default",
        draft: { ...base, mode: "auto" },
        selectedVoice: null,
      }).style_caption,
    ).toBe("");
    expect(
      buildJobPayload({
        family: "irodori-v5",
        labelId: "default",
        draft: { ...base, mode: "both" },
        selectedVoice: null,
      }).style_caption,
    ).toBe("怒鳴るように");
  });

  it("prefers engine default model during initial reconciliation and reconciles removed voices", () => {
    const tabsWithDefault = buildFamilyTabs({
      ...FULL_INFO,
      engines: [
        FULL_INFO.engines![0],
        {
          ...FULL_INFO.engines![1],
          default_model: "MioTTS-1.2B-Q8_0.gguf",
          models: [
            { id: "MioTTS-0.4B-Q8_0.gguf", label: "0.4B", default: false },
            { id: "MioTTS-1.2B-Q8_0.gguf", label: "1.2B", default: true },
          ],
        },
      ],
    });
    const mioModels = tabsWithDefault[2].models;
    expect(reconcileFamilyModels(createFamilyDraft(), mioModels)).toEqual({
      selectedModels: ["mio-tts::MioTTS-1.2B-Q8_0.gguf"],
      modelsInitialized: true,
    });

    expect(reconcileVoiceSelection("7", [{ id: 7 }])).toBe("7");
    expect(reconcileVoiceSelection("99", [{ id: 7 }])).toBe("");
    expect(reconcileVoiceSelection("", [{ id: 7 }])).toBe("");
  });
});
