import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { commands, type VoiceInkSyncStatus } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { useSettings } from "../../../hooks/useSettings";
import { Button } from "../../ui/Button";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

/** Import of prompts, dictionary, provider and API keys from VoiceInk. */
export const VoiceInkSync: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const sync = getSetting("voiceink_sync");
  const enabled = sync?.enabled ?? false;
  const importApiKeys = sync?.import_api_keys ?? true;
  const chosenFolder = sync?.folder ?? null;

  const [status, setStatus] = useState<VoiceInkSyncStatus | null>(null);
  const [busy, setBusy] = useState(false);

  const refreshStatus = useCallback(async () => {
    const result = await commands.getVoiceinkSyncStatus();
    if (result.status === "ok") setStatus(result.data);
  }, []);

  // The folder in use depends on the chosen one; an import can create it.
  useEffect(() => {
    refreshStatus();
  }, [refreshStatus, chosenFolder, sync?.last_sync, sync?.last_error]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
    } finally {
      setBusy(false);
    }
  };

  const chooseFolder = () =>
    run(async () => {
      const selected = await open({
        directory: true,
        multiple: false,
        defaultPath: status?.folder ?? undefined,
      });
      if (typeof selected === "string") {
        await commands.changeVoiceinkSyncFolderSetting(selected);
      }
    });

  const syncNow = () =>
    run(async () => {
      const result = await commands.voiceinkSyncNow();
      if (result.status === "error") {
        notify({
          title: t("settings.voiceinkSync.failed"),
          detail: result.error,
        });
        return;
      }
      const report = result.data;
      notify({
        title: t("settings.voiceinkSync.imported", {
          prompts: report.prompts,
          words: report.words,
          replacements: report.replacements,
          apiKeys: report.api_keys,
          modes: report.modes,
        }),
        detail:
          report.problems.length > 0 ? report.problems.join("\n") : undefined,
      });
    });

  const lastSync = sync?.last_sync
    ? new Date(sync.last_sync).toLocaleString()
    : null;

  return (
    <>
      <ToggleSwitch
        checked={enabled}
        onChange={(value) =>
          run(() => commands.changeVoiceinkSyncEnabledSetting(value))
        }
        isUpdating={busy}
        label={t("settings.voiceinkSync.enabled.label")}
        description={t("settings.voiceinkSync.enabled.description")}
        descriptionMode="tooltip"
        grouped={true}
      />
      <SettingContainer
        title={t("settings.voiceinkSync.folder.title")}
        description={t("settings.voiceinkSync.folder.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="stacked"
      >
        <div className="flex items-center gap-2">
          <div className="flex-1 min-w-0 px-2 py-2 bg-wash border border-line-strong rounded-lg text-xs font-mono break-all select-text cursor-text">
            {status?.folder ?? t("settings.voiceinkSync.folder.none")}
          </div>
          <Button
            onClick={chooseFolder}
            variant="secondary"
            size="sm"
            disabled={busy}
            className="px-3 py-2"
          >
            {t("settings.voiceinkSync.folder.choose")}
          </Button>
          {chosenFolder && (
            <Button
              onClick={() =>
                run(() => commands.changeVoiceinkSyncFolderSetting(null))
              }
              variant="secondary"
              size="sm"
              disabled={busy}
              className="px-3 py-2"
            >
              {t("settings.voiceinkSync.folder.useDefault")}
            </Button>
          )}
        </div>
        {status && !status.folder_found && (
          <p className="text-xs text-ink-3 mt-2">
            {t("settings.voiceinkSync.folder.notFound")}
          </p>
        )}
      </SettingContainer>
      <ToggleSwitch
        checked={importApiKeys}
        onChange={(value) =>
          run(() => commands.changeVoiceinkSyncApiKeysSetting(value))
        }
        isUpdating={busy}
        label={t("settings.voiceinkSync.apiKeys.label")}
        description={t("settings.voiceinkSync.apiKeys.description")}
        descriptionMode="tooltip"
        grouped={true}
      />
      <SettingContainer
        title={t("settings.voiceinkSync.now.title")}
        description={t("settings.voiceinkSync.now.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="horizontal"
      >
        <div className="flex items-center gap-3">
          <span className="text-xs text-ink-3">
            {lastSync
              ? t("settings.voiceinkSync.now.last", {
                  when: lastSync,
                  device: sync?.last_source ?? "VoiceInk",
                })
              : t("settings.voiceinkSync.now.never")}
          </span>
          <Button
            onClick={syncNow}
            variant="primary"
            size="md"
            disabled={busy || !status?.folder_found}
          >
            {t("settings.voiceinkSync.now.button")}
          </Button>
        </div>
      </SettingContainer>
      {sync?.last_error && (
        <p className="px-4 py-2 text-xs text-ink-3 break-words">
          {t("settings.voiceinkSync.lastError", { error: sync.last_error })}
        </p>
      )}
    </>
  );
};
