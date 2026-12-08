import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import Workbench from "./Workbench.svelte";
import { info, labelsState, voicesState } from "../lib/state.svelte";

const MOCK_INFO = {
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
  modes: [{ id: "design", label: "ボイスデザイン" }],
  devices: ["cuda"],
  precisions: { cuda: ["bf16"] },
  max_candidates: 32,
  v5_supported: true,
  emoji_groups: [
    {
      title: "基本",
      items: [{ emoji: "😊", label: "笑顔", description: "明るく" }],
    },
  ],
  v5_tag_groups: [
    {
      title: "囲みタグ",
      items: [
        {
          label: "ささやき",
          tag: "<whisper>...</whisper>",
          open: "<whisper>",
          close: "</whisper>",
          scoped: true,
          description: "ささやき声",
        },
      ],
    },
  ],
};

const MOCK_VOICES = [
  {
    id: 1,
    created_at: "",
    name: "話者V5",
    engine: "irodori",
    model: "Aratako/Irodori-TTS-v5-Small",
    caption: "落ち着いた声",
    preset_id: "",
    engine_params: {},
    source_generation_id: null,
    revision: 1,
    audio_url: "/media/v1.wav",
  },
  {
    id: 2,
    created_at: "",
    name: "話者V4",
    engine: "irodori",
    model: "Aratako/Irodori-TTS-v4.1-Small",
    caption: "明るい声",
    preset_id: "",
    engine_params: {},
    source_generation_id: null,
    revision: 1,
    audio_url: "/media/v2.wav",
  },
  {
    id: 3,
    created_at: "",
    name: "話者Mio",
    engine: "mio-tts",
    model: "MioTTS-1.2B-Q8_0.gguf",
    caption: "",
    preset_id: "jp_female",
    engine_params: {},
    source_generation_id: null,
    revision: 1,
    audio_url: "/media/v3.wav",
  },
];

const MOCK_JOBS = [
  {
    id: "job-v5",
    label_id: "default",
    created_at: "",
    text: "V5のテスト発話",
    voice_id: null,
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
    takes: [
      {
        id: "tk-v5",
        job_id: "job-v5",
        position: 0,
        created_at: "",
        engine: "irodori",
        model: "Aratako/Irodori-TTS-v5-Small",
        preset_id: "",
        seed: "100",
        params: {},
        status: "done",
        error: "",
        generation_id: 1,
        audio_url: "/media/1.wav",
        favorite: false,
      },
    ],
  },
  {
    id: "job-v4",
    label_id: "default",
    created_at: "",
    text: "V4のテスト発話",
    voice_id: null,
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
    takes: [
      {
        id: "tk-v4",
        job_id: "job-v4",
        position: 0,
        created_at: "",
        engine: "irodori",
        model: "Aratako/Irodori-TTS-v4.1-Small",
        preset_id: "",
        seed: "200",
        params: {},
        status: "done",
        error: "",
        generation_id: 2,
        audio_url: "/media/2.wav",
        favorite: false,
      },
    ],
  },
  {
    id: "job-mio",
    label_id: "default",
    created_at: "",
    text: "Mioのテスト発話",
    voice_id: null,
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
    takes: [
      {
        id: "tk-mio",
        job_id: "job-mio",
        position: 0,
        created_at: "",
        engine: "mio-tts",
        model: "MioTTS-1.2B-Q8_0.gguf",
        preset_id: "jp_female",
        seed: "300",
        params: {},
        status: "done",
        error: "",
        generation_id: 3,
        audio_url: "/media/3.wav",
        favorite: false,
      },
    ],
  },
];

function stubApis() {
  const postedJobs: Record<string, unknown>[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn<typeof fetch>().mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url === "/api/jobs" && method === "POST") {
        const body = JSON.parse(String(init?.body ?? "{}")) as Record<
          string,
          unknown
        >;
        postedJobs.push(body);
        return new Response(JSON.stringify(MOCK_JOBS[0]), { status: 202 });
      }
      let payload: unknown = {};
      if (url === "/api/info") payload = MOCK_INFO;
      else if (url === "/api/voices") payload = { voices: MOCK_VOICES };
      else if (url === "/api/references")
        payload = {
          references: [
            { id: 10, name: "sample.wav", audio_url: "/ref/10.wav" },
          ],
        };
      else if (url.startsWith("/api/jobs")) payload = { jobs: MOCK_JOBS };
      else if (url === "/api/labels")
        payload = {
          labels: [
            {
              id: "default",
              name: "既定",
              position: 0,
              created_at: "",
              job_count: 3,
            },
          ],
        };
      else if (url === "/api/hold")
        payload = {
          held: false,
          hold: null,
          idle: true,
          queued: 0,
          running: 0,
        };
      return new Response(JSON.stringify(payload), { status: 200 });
    }),
  );
  return { postedJobs };
}

describe("Workbench", () => {
  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    info.value = null;
    voicesState.items = [];
    labelsState.activeId = "default";
    window.history.replaceState(null, "", "/");
  });

  it("separates generation form and gacha job list per model family and preserves drafts across tabs", async () => {
    stubApis();
    render(Workbench);

    const tablist = await screen.findByRole("tablist", { name: "モデル系統" });
    const v5Tab = within(tablist).getByRole("tab", { name: /Irodori v5/ });
    const v4Tab = within(tablist).getByRole("tab", { name: /Irodori v4\.1/ });
    const mioTab = within(tablist).getByRole("tab", { name: /MioTTS/ });

    // Defaults to Irodori v5 with only v5 jobs and v5 controls
    await waitFor(() => {
      expect(v5Tab.getAttribute("aria-selected")).toBe("true");
      expect(screen.getByText("V5のテスト発話")).toBeTruthy();
    });
    expect(screen.queryByText("V4のテスト発話")).toBeNull();
    expect(screen.queryByText("Mioのテスト発話")).toBeNull();
    expect(screen.getByLabelText("声質（誰が話すか・Voice）")).toBeTruthy();
    expect(screen.getByText("タグを挿入（ささやき・笑い・演技）")).toBeTruthy();

    // Type a v5 draft text
    const textArea = screen.getByLabelText(
      "読み上げる文章",
    ) as HTMLTextAreaElement;
    await fireEvent.input(textArea, { target: { value: "v5の下書き" } });

    // Switch to Irodori v4.1 via keyboard ArrowRight
    await fireEvent.keyDown(v5Tab, { key: "ArrowRight" });
    await waitFor(() => {
      expect(v4Tab.getAttribute("aria-selected")).toBe("true");
      expect(screen.getByText("V4のテスト発話")).toBeTruthy();
    });
    expect(window.location.search).toBe("?family=irodori-v4");
    expect(screen.queryByText("V5のテスト発話")).toBeNull();
    expect(screen.queryByLabelText("声質（誰が話すか・Voice）")).toBeNull();
    expect(screen.getByLabelText("話し方（キャプション）")).toBeTruthy();
    expect(screen.getByText("絵文字を挿入（v4）")).toBeTruthy();

    // Switch to MioTTS
    await fireEvent.click(mioTab);
    await waitFor(() => {
      expect(mioTab.getAttribute("aria-selected")).toBe("true");
      expect(screen.getByText("Mioのテスト発話")).toBeTruthy();
    });
    expect(window.location.search).toBe("?family=mio-tts");
    expect(screen.getByLabelText("MioTTS プリセット")).toBeTruthy();
    expect(screen.queryByText("絵文字を挿入（v4）")).toBeNull();
    expect(screen.queryByText("タグを挿入（ささやき・笑い・演技）")).toBeNull();

    // Switch back to v5 and confirm the v5 draft survived
    await fireEvent.click(v5Tab);
    await waitFor(() => {
      expect(
        (screen.getByLabelText("読み上げる文章") as HTMLTextAreaElement).value,
      ).toBe("v5の下書き");
    });
  });

  it("unchecks even the last selected model checkbox cleanly and re-checks reliably", async () => {
    const { postedJobs } = stubApis();
    render(Workbench);

    const stdBox = (await screen.findByLabelText(
      "v5（標準）",
    )) as HTMLInputElement;
    const int8Box = screen.getByLabelText(
      "v5（省メモリ・INT8）",
    ) as HTMLInputElement;

    // Initial state: first v5 model checked, second unchecked
    await waitFor(() => expect(stdBox.checked).toBe(true));
    expect(int8Box.checked).toBe(false);

    const textArea = screen.getByLabelText("読み上げる文章");
    await fireEvent.input(textArea, { target: { value: "こんにちは" } });

    const submitBtn = screen.getByRole("button", {
      name: "生成をキューに追加",
    }) as HTMLButtonElement;
    expect(submitBtn.disabled).toBe(false);

    // Unchecking the ONLY checked box must actually uncheck it and disable submit
    await fireEvent.click(stdBox);
    await waitFor(() => {
      expect(stdBox.checked).toBe(false);
      expect(submitBtn.disabled).toBe(true);
    });
    expect(
      screen.getByText("モデルを 1 つ以上選択してください。"),
    ).toBeTruthy();

    // Re-checking the second model must check only that model and submit it
    await fireEvent.click(int8Box);
    await waitFor(() => {
      expect(int8Box.checked).toBe(true);
      expect(stdBox.checked).toBe(false);
      expect(submitBtn.disabled).toBe(false);
    });

    await fireEvent.submit(submitBtn.closest("form")!);
    await waitFor(() => expect(postedJobs.length).toBe(1));
    expect(postedJobs[0].targets).toEqual([
      {
        engine: "irodori",
        model: "Aratako/Irodori-TTS-v5-Small-Quantized/int8-weight-only",
        count: 1,
      },
    ]);
  });

  it("hides model checkboxes when a family voice is chosen and strips stale reference_ids on mode switch", async () => {
    const { postedJobs } = stubApis();
    render(Workbench);

    const voiceSelect = (await screen.findByLabelText(
      "話者（任意）",
    )) as HTMLSelectElement;

    // Only v5 voice is listed in the v5 tab once voices finish loading
    await waitFor(() => {
      const optionTexts = Array.from(voiceSelect.options).map((o) => o.text);
      expect(optionTexts).toContain("話者V5");
      expect(optionTexts).not.toContain("話者V4");
      expect(optionTexts).not.toContain("話者Mio");
    });

    // Choose clone mode and pick a reference audio, then switch back to design mode
    const modeSelect = screen.getByLabelText("生成方式");
    await fireEvent.change(modeSelect, { target: { value: "clone" } });
    const refSelect = await screen.findByLabelText("参照音声の選択");
    await fireEvent.change(refSelect, { target: { value: "10" } });
    await fireEvent.change(modeSelect, { target: { value: "design" } });

    await fireEvent.input(screen.getByLabelText("読み上げる文章"), {
      target: { value: "声質テスト" },
    });
    await fireEvent.input(screen.getByLabelText("声質（誰が話すか・Voice）"), {
      target: { value: "落ち着いた声" },
    });

    const form = screen
      .getByRole("button", { name: "生成をキューに追加" })
      .closest("form")!;
    await fireEvent.submit(form);
    await waitFor(() => expect(postedJobs.length).toBe(1));
    expect(postedJobs[0].reference_ids).toEqual([]);
    expect(postedJobs[0].voice_caption).toBe("落ち着いた声");

    // Now pick a registered voice: model checkboxes disappear and targets is empty
    await fireEvent.change(voiceSelect, { target: { value: "1" } });
    await waitFor(() => {
      expect(screen.queryByLabelText("v5（標準）")).toBeNull();
      expect(screen.getByText("選択中の話者モデル")).toBeTruthy();
    });

    await fireEvent.submit(form);
    await waitFor(() => expect(postedJobs.length).toBe(2));
    expect(postedJobs[1].voice_id).toBe(1);
    expect(postedJobs[1].targets).toEqual([]);
    expect(postedJobs[1].reference_ids).toEqual([]);
  });

  it("hides MioTTS preset selector when reference audio is chosen and disables unavailable models", async () => {
    const unavailableInfo = {
      ...MOCK_INFO,
      engines: [
        MOCK_INFO.engines[0],
        {
          ...MOCK_INFO.engines[1],
          available: false,
          error: "connection refused",
        },
      ],
    };
    vi.stubGlobal(
      "fetch",
      vi.fn<typeof fetch>().mockImplementation(async (input) => {
        const url = String(input);
        let payload: unknown = {};
        if (url === "/api/info") payload = unavailableInfo;
        else if (url === "/api/voices") payload = { voices: [] };
        else if (url === "/api/references")
          payload = {
            references: [
              { id: 10, name: "sample.wav", audio_url: "/ref/10.wav" },
            ],
          };
        else if (url.startsWith("/api/jobs")) payload = { jobs: [] };
        else if (url === "/api/labels") payload = { labels: [] };
        else if (url === "/api/hold")
          payload = {
            held: false,
            hold: null,
            idle: true,
            queued: 0,
            running: 0,
          };
        return new Response(JSON.stringify(payload), { status: 200 });
      }),
    );

    render(Workbench);
    const mioTab = await screen.findByRole("tab", { name: /MioTTS/ });
    await fireEvent.click(mioTab);

    await waitFor(() => {
      const box = screen.getByLabelText("1.2B") as HTMLInputElement;
      expect(box.disabled).toBe(true);
      expect(box.checked).toBe(false);
    });

    const refSelect = screen.getByLabelText("参照音声の選択");
    expect(screen.getByLabelText("MioTTS プリセット")).toBeTruthy();
    await fireEvent.change(refSelect, { target: { value: "10" } });
    await waitFor(() => {
      expect(screen.queryByLabelText("MioTTS プリセット")).toBeNull();
    });
    await fireEvent.change(refSelect, { target: { value: "" } });
    await waitFor(() => {
      expect(screen.getByLabelText("MioTTS プリセット")).toBeTruthy();
    });
  });
});
