import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../../hooks/useSettings";
import { Input } from "../../ui/Input";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { PostProcessingToggle } from "../PostProcessingToggle";

const MIN_TIMEOUT_SECS = 5;
const MAX_TIMEOUT_SECS = 300;
const DEFAULT_TIMEOUT_SECS = 30;

/** When post-processing runs, and how long it may take. */
export const EnhancementBehavior: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const enabled = getSetting("post_process_enabled") ?? false;
  const auto = getSetting("post_process_auto") ?? false;
  const timeout =
    getSetting("post_process_timeout_secs") ?? DEFAULT_TIMEOUT_SECS;

  // Typed locally and saved on blur, so a half-typed number is not clamped.
  const [timeoutDraft, setTimeoutDraft] = useState(String(timeout));
  useEffect(() => setTimeoutDraft(String(timeout)), [timeout]);

  const commitTimeout = () => {
    const parsed = parseInt(timeoutDraft, 10);
    if (isNaN(parsed)) {
      setTimeoutDraft(String(timeout));
      return;
    }
    const clamped = Math.min(
      MAX_TIMEOUT_SECS,
      Math.max(MIN_TIMEOUT_SECS, parsed),
    );
    setTimeoutDraft(String(clamped));
    if (clamped !== timeout) {
      updateSetting("post_process_timeout_secs", clamped);
    }
  };

  return (
    <>
      <PostProcessingToggle descriptionMode="tooltip" grouped={true} />
      <ToggleSwitch
        checked={auto}
        onChange={(value) => updateSetting("post_process_auto", value)}
        isUpdating={isUpdating("post_process_auto")}
        disabled={!enabled}
        label={t("settings.postProcessing.behavior.auto.label")}
        description={t("settings.postProcessing.behavior.auto.description")}
        descriptionMode="tooltip"
        grouped={true}
      />
      <SettingContainer
        title={t("settings.postProcessing.behavior.timeout.title")}
        description={t("settings.postProcessing.behavior.timeout.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="horizontal"
      >
        <div className="flex items-center space-x-2">
          <Input
            type="number"
            min={MIN_TIMEOUT_SECS}
            max={MAX_TIMEOUT_SECS}
            value={timeoutDraft}
            onChange={(event) => setTimeoutDraft(event.target.value)}
            onBlur={commitTimeout}
            disabled={isUpdating("post_process_timeout_secs")}
            className="w-20"
          />
          <span className="text-sm text-text">
            {t("settings.postProcessing.behavior.timeout.seconds")}
          </span>
        </div>
      </SettingContainer>
    </>
  );
};
