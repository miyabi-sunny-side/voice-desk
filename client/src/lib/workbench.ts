// Pure helpers for model-family separation and selection state in Workbench.
// Kept free of DOM and fetch so every state transition and payload can be unit-tested.

import type {
  Info,
  JobRecord,
  MioLlmParams,
  TakeTargetInput,
  Voice,
} from "./api";
import { isV5ModelId } from "./create";

export type ModelFamilyId = "irodori-v5" | "irodori-v4" | "mio-tts";
export type IrodoriMode = "design" | "clone" | "both" | "auto";

export const MODEL_FAMILY_ORDER: readonly ModelFamilyId[] = [
  "irodori-v5",
  "irodori-v4",
  "mio-tts",
];

export const MODEL_FAMILY_LABELS: Record<ModelFamilyId, string> = {
  "irodori-v5": "Irodori v5",
  "irodori-v4": "Irodori v4.1",
  "mio-tts": "MioTTS",
};

export interface FamilyModelOption {
  key: string;
  engine: string;
  engineLabel: string;
  available: boolean;
  id: string;
  label: string;
  v5: boolean;
  isDefault: boolean;
  family: ModelFamilyId;
}

export interface ModelFamilyTab {
  id: ModelFamilyId;
  label: string;
  engineId: string;
  available: boolean;
  models: FamilyModelOption[];
  error: string | null;
}

export interface FamilyDraft {
  text: string;
  voiceId: string;
  selectedModels: string[];
  modelsInitialized: boolean;
  mode: IrodoriMode;
  caption: string;
  voiceCaption: string;
  styleCaption: string;
  cfgScaleVoice: number;
  cfgScaleStyle: number;
  cfgScaleTag: number;
  presetId: string;
  referenceId: string;
  count: number;
  speed: number;
  silence: number;
  seed: string;
  dictionaryEnabled: boolean;
  temperature: string;
  topP: string;
}

export interface ValidationState {
  canSubmit: boolean;
  reason: string;
}

export function isModelFamilyId(
  value: string | null | undefined,
): value is ModelFamilyId {
  return (
    value === "irodori-v5" || value === "irodori-v4" || value === "mio-tts"
  );
}

export function modelFamilyOf(
  engine: string,
  modelId: string | null | undefined,
  v5Flag?: boolean,
): ModelFamilyId {
  if (engine === "mio-tts") return "mio-tts";
  if (v5Flag === true || isV5ModelId(modelId)) return "irodori-v5";
  return "irodori-v4";
}

export function voiceFamilyOf(
  voice: Pick<Voice, "engine" | "model">,
): ModelFamilyId {
  return modelFamilyOf(voice.engine, voice.model);
}

export function jobMatchesFamily(
  job: Pick<JobRecord, "takes" | "voice_id" | "base_params">,
  family: ModelFamilyId,
  voices: Pick<Voice, "id" | "engine" | "model">[] = [],
): boolean {
  if (job.takes.length > 0) {
    return job.takes.some((t) => modelFamilyOf(t.engine, t.model) === family);
  }
  if (job.voice_id !== null) {
    const found = voices.find((v) => v.id === job.voice_id);
    if (found) return voiceFamilyOf(found) === family;
  }
  const params = job.base_params ?? {};
  if (
    "voice_caption" in params ||
    "style_caption" in params ||
    "cfg_scale_voice" in params
  ) {
    return family === "irodori-v5";
  }
  return family === "irodori-v4";
}

export function buildFamilyTabs(
  info: Info | null,
  jobs: Pick<JobRecord, "takes" | "voice_id" | "base_params">[] = [],
  voices: Pick<Voice, "id" | "engine" | "model">[] = [],
): ModelFamilyTab[] {
  if (!info) return [];
  const engines = info.engines ?? [];
  const irodori = engines.find((e) => e.id === "irodori");
  const mio = engines.find((e) => e.id === "mio-tts");

  const toOption = (
    engineId: string,
    engineLabel: string,
    available: boolean,
    defaultModelId: string | null | undefined,
    m: { id: string; label: string; v5?: boolean; default?: boolean },
  ): FamilyModelOption => {
    const family = modelFamilyOf(engineId, m.id, m.v5);
    return {
      key: `${engineId}::${m.id}`,
      engine: engineId,
      engineLabel,
      available,
      id: m.id,
      label: m.label,
      v5: family === "irodori-v5",
      isDefault: Boolean(
        m.default || (defaultModelId && m.id === defaultModelId),
      ),
      family,
    };
  };

  const irodoriModels = (irodori?.models ?? []).map((m) =>
    toOption(
      "irodori",
      irodori?.label ?? "Irodori-TTS",
      irodori?.available ?? false,
      irodori?.default_model,
      m,
    ),
  );
  const v5Models = irodoriModels.filter((m) => m.family === "irodori-v5");
  const v4Models = irodoriModels.filter((m) => m.family === "irodori-v4");
  const mioModels = (mio?.models ?? []).map((m) =>
    toOption(
      "mio-tts",
      mio?.label ?? "MioTTS",
      mio?.available ?? false,
      mio?.default_model,
      m,
    ),
  );

  const hasJobIn = (family: ModelFamilyId) =>
    jobs.some((j) => jobMatchesFamily(j, family, voices));

  const tabs: ModelFamilyTab[] = [];

  if (v5Models.length > 0 || info.v5_supported || hasJobIn("irodori-v5")) {
    tabs.push({
      id: "irodori-v5",
      label: MODEL_FAMILY_LABELS["irodori-v5"],
      engineId: "irodori",
      available: Boolean(irodori?.available && v5Models.length > 0),
      models: v5Models,
      error: irodori?.error ?? null,
    });
  }

  if (v4Models.length > 0 || irodori || hasJobIn("irodori-v4")) {
    tabs.push({
      id: "irodori-v4",
      label: MODEL_FAMILY_LABELS["irodori-v4"],
      engineId: "irodori",
      available: Boolean(irodori?.available && v4Models.length > 0),
      models: v4Models,
      error: irodori?.error ?? null,
    });
  }

  if (mio || hasJobIn("mio-tts")) {
    tabs.push({
      id: "mio-tts",
      label: MODEL_FAMILY_LABELS["mio-tts"],
      engineId: "mio-tts",
      available: Boolean(mio?.available && mioModels.length > 0),
      models: mioModels,
      error: mio?.error ?? null,
    });
  }

  return tabs;
}

export function parseFamilyQuery(search: string): ModelFamilyId | null {
  const value = new URLSearchParams(search).get("family");
  return isModelFamilyId(value) ? value : null;
}

export function pickInitialFamily(
  tabs: ModelFamilyTab[],
  requested: string | null | undefined,
): ModelFamilyId {
  if (isModelFamilyId(requested) && tabs.some((t) => t.id === requested)) {
    return requested;
  }
  const firstAvailable = tabs.find((t) => t.available && t.models.length > 0);
  if (firstAvailable) return firstAvailable.id;
  return tabs[0]?.id ?? "irodori-v5";
}

export function createFamilyDraft(defaultPreset = "jp_female"): FamilyDraft {
  return {
    text: "",
    voiceId: "",
    selectedModels: [],
    modelsInitialized: false,
    mode: "design",
    caption: "",
    voiceCaption: "",
    styleCaption: "",
    cfgScaleVoice: 3.0,
    cfgScaleStyle: 5.0,
    cfgScaleTag: 5.0,
    presetId: defaultPreset,
    referenceId: "",
    count: 1,
    speed: 1.0,
    silence: 0.0,
    seed: "",
    dictionaryEnabled: true,
    temperature: "",
    topP: "",
  };
}

export function createInitialDrafts(
  defaultPreset = "jp_female",
): Record<ModelFamilyId, FamilyDraft> {
  return {
    "irodori-v5": createFamilyDraft(defaultPreset),
    "irodori-v4": createFamilyDraft(defaultPreset),
    "mio-tts": createFamilyDraft(defaultPreset),
  };
}

/**
 * Reconciles selected models against the currently available models in a family.
 * Initializes with the family's default (or first) available model once; never
 * forces re-selection after the user explicitly unchecked all checkboxes.
 */
export function reconcileFamilyModels(
  draft: Pick<FamilyDraft, "selectedModels" | "modelsInitialized">,
  models: FamilyModelOption[],
): { selectedModels: string[]; modelsInitialized: boolean } {
  const available = models.filter((m) => m.available);
  const validKeys = new Set(available.map((m) => m.key));

  if (!draft.modelsInitialized) {
    if (available.length === 0) {
      return { selectedModels: [], modelsInitialized: false };
    }
    const preferred = available.find((m) => m.isDefault) ?? available[0];
    return { selectedModels: [preferred.key], modelsInitialized: true };
  }

  const kept = draft.selectedModels.filter((k) => validKeys.has(k));
  return { selectedModels: kept, modelsInitialized: true };
}

/**
 * Deterministically toggles a model checkbox. Unchecking always removes the
 * model even when it is the last checked item; checking ignores unknown or
 * unavailable keys.
 */
export function toggleModelSelection(
  current: string[],
  key: string,
  checked: boolean,
  allowedKeys: ReadonlySet<string>,
): string[] {
  if (!checked) {
    return current.filter((k) => k !== key);
  }
  if (!allowedKeys.has(key)) {
    return [...current];
  }
  if (current.includes(key)) {
    return [...current];
  }
  return [...current, key];
}

export function reconcileVoiceSelection(
  voiceId: string,
  familyVoices: Pick<Voice, "id">[],
): string {
  if (!voiceId) return "";
  return familyVoices.some((v) => String(v.id) === voiceId) ? voiceId : "";
}

export function validateFamilyDraft(
  family: ModelFamilyId,
  draft: FamilyDraft,
  tab: ModelFamilyTab | undefined,
  selectedVoice: Voice | null,
): ValidationState {
  if (!draft.text.trim()) {
    return { canSubmit: false, reason: "" };
  }
  if (!tab || !tab.available) {
    return {
      canSubmit: false,
      reason: `${tab?.label ?? "このエンジン"} は現在利用できません。`,
    };
  }
  if (!selectedVoice) {
    if (draft.selectedModels.length === 0) {
      return {
        canSubmit: false,
        reason: "モデルを 1 つ以上選択してください。",
      };
    }
    if (
      (family === "irodori-v5" || family === "irodori-v4") &&
      (draft.mode === "clone" || draft.mode === "both") &&
      !draft.referenceId
    ) {
      return {
        canSubmit: false,
        reason: "この方式では参照音声を選択してください。",
      };
    }
  }
  return { canSubmit: true, reason: "" };
}

function parseOptionalNumber(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const val = Number(trimmed);
  return Number.isFinite(val) ? val : undefined;
}

export function parseMioLlm(
  temperature: string,
  topP: string,
): MioLlmParams | undefined {
  const parsedTemp = parseOptionalNumber(temperature);
  const parsedTopP = parseOptionalNumber(topP);
  if (parsedTemp === undefined && parsedTopP === undefined) {
    return undefined;
  }
  return {
    temperature: parsedTemp,
    top_p: parsedTopP,
  };
}

export function buildJobPayload(params: {
  family: ModelFamilyId;
  labelId: string;
  draft: FamilyDraft;
  selectedVoice: Voice | null;
}): Record<string, unknown> {
  const { family, labelId, draft, selectedVoice } = params;
  const trimmedSeed = draft.seed.trim();
  const mioLlm =
    family === "mio-tts"
      ? parseMioLlm(draft.temperature, draft.topP)
      : undefined;

  const base: Record<string, unknown> = {
    label_id: labelId,
    text: draft.text,
    voice_id: selectedVoice ? selectedVoice.id : null,
    dictionary_enabled: draft.dictionaryEnabled,
    speed: draft.speed,
    silence: draft.silence,
  };

  if (selectedVoice) {
    // Delegate engine, model, and preset resolution to the chosen voice on the server.
    base.targets = [];
    base.count = draft.count;
    base.reference_ids = [];
    if (trimmedSeed) {
      base.seed = trimmedSeed;
    }
    if (family === "irodori-v5") {
      base.voice_caption = "";
      base.style_caption = draft.styleCaption;
      base.cfg_scale_voice = draft.cfgScaleVoice;
      base.cfg_scale_style = draft.cfgScaleStyle;
      base.cfg_scale_tag = draft.cfgScaleTag;
    } else if (family === "mio-tts" && mioLlm) {
      base.llm = mioLlm;
    }
    return base;
  }

  const targets: TakeTargetInput[] = draft.selectedModels.map((key) => {
    const sep = key.indexOf("::");
    const engine = sep >= 0 ? key.slice(0, sep) : "";
    const model = sep >= 0 ? key.slice(sep + 2) : key;
    const target: TakeTargetInput = { engine, model, count: draft.count };
    if (trimmedSeed) {
      target.seed = trimmedSeed;
    }
    if (family === "mio-tts") {
      if (!draft.referenceId && draft.presetId) {
        target.preset_id = draft.presetId;
      }
      if (mioLlm) {
        target.llm = mioLlm;
      }
    }
    return target;
  });

  base.targets = targets;

  if (family === "irodori-v5") {
    const usesRef = draft.mode === "clone" || draft.mode === "both";
    const usesStyle = draft.mode === "design" || draft.mode === "both";
    base.mode = draft.mode;
    base.voice_caption = draft.mode === "design" ? draft.voiceCaption : "";
    base.style_caption = usesStyle ? draft.styleCaption : "";
    base.cfg_scale_voice = draft.cfgScaleVoice;
    base.cfg_scale_style = draft.cfgScaleStyle;
    base.cfg_scale_tag = draft.cfgScaleTag;
    base.reference_ids =
      usesRef && draft.referenceId ? [Number(draft.referenceId)] : [];
  } else if (family === "irodori-v4") {
    const usesRef = draft.mode === "clone" || draft.mode === "both";
    base.mode = draft.mode;
    base.caption =
      draft.mode === "design" || draft.mode === "both" ? draft.caption : "";
    base.reference_ids =
      usesRef && draft.referenceId ? [Number(draft.referenceId)] : [];
  } else {
    base.reference_ids = draft.referenceId ? [Number(draft.referenceId)] : [];
    if (!draft.referenceId && draft.presetId) {
      base.preset_id = draft.presetId;
    }
  }

  return base;
}
