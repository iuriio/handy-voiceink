import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type DictationMode } from "@/bindings";
import { Dropdown } from "@/components/ui";
import { useSettings } from "../../../hooks/useSettings";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { SettingContainer } from "../../ui/SettingContainer";
import { Switch } from "../../ui/Switch";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

/** Dropdown value for "use the global choice". */
const GLOBAL = "";

interface ModeCardProps {
  mode: DictationMode;
  prompts: { value: string; label: string }[];
  providers: { value: string; label: string }[];
  disabled: boolean;
  onChange: (mode: DictationMode) => void;
  onRemove: () => void;
}

const ModeCard: React.FC<ModeCardProps> = ({
  mode,
  prompts,
  providers,
  disabled,
  onChange,
  onRemove,
}) => {
  const { t } = useTranslation();
  const apps = (mode.apps ?? []).join(", ");

  // Text is typed locally and saved on blur, not on every key.
  const [name, setName] = useState(mode.name);
  const [appsDraft, setAppsDraft] = useState(apps);
  const [model, setModel] = useState(mode.model ?? "");
  useEffect(() => setName(mode.name), [mode.name]);
  useEffect(() => setAppsDraft(apps), [apps]);
  useEffect(() => setModel(mode.model ?? ""), [mode.model]);

  const macApps = (mode.mac_apps ?? []).map((app) => app.name || app.bundle_id);
  const labelClass = "text-xs text-ink-3 w-28 shrink-0";

  return (
    <div className="px-4 py-3 space-y-2">
      <div className="flex items-center gap-2">
        <Input
          type="text"
          className="flex-1 min-w-0"
          variant="compact"
          value={name}
          onChange={(event) => setName(event.target.value)}
          onBlur={() => name !== mode.name && onChange({ ...mode, name })}
          placeholder={t("settings.modes.namePlaceholder")}
          disabled={disabled || mode.synced}
        />
        {mode.synced && (
          <span className="text-xs text-ink-3">
            {t("settings.modes.synced")}
          </span>
        )}
        <Switch
          checked={mode.enabled ?? true}
          onChange={(enabled) => onChange({ ...mode, enabled })}
          disabled={disabled}
          ariaLabel={t("settings.modes.enabled", { name: mode.name })}
        />
        {!mode.synced && (
          <Button
            onClick={onRemove}
            variant="danger-ghost"
            size="sm"
            disabled={disabled}
          >
            {t("settings.modes.remove")}
          </Button>
        )}
      </div>

      <div className="flex items-center gap-2">
        <span className={labelClass}>{t("settings.modes.apps")}</span>
        <Input
          type="text"
          className="flex-1 min-w-0"
          variant="compact"
          value={appsDraft}
          onChange={(event) => setAppsDraft(event.target.value)}
          onBlur={() =>
            appsDraft !== apps &&
            onChange({
              ...mode,
              apps: appsDraft
                .split(",")
                .map((app) => app.trim())
                .filter(Boolean),
            })
          }
          placeholder={t("settings.modes.appsPlaceholder")}
          disabled={disabled}
        />
      </div>
      {macApps.length > 0 && (
        <p className="text-xs text-ink-3">
          {t("settings.modes.macApps", { apps: macApps.join(", ") })}
        </p>
      )}

      <div className="flex items-center gap-2">
        <span className={labelClass}>{t("settings.modes.default")}</span>
        <Switch
          checked={mode.is_default ?? false}
          onChange={(is_default) => onChange({ ...mode, is_default })}
          disabled={disabled}
          ariaLabel={t("settings.modes.default")}
        />
        <span className={`${labelClass} ms-4`}>
          {t("settings.modes.enhance")}
        </span>
        <Switch
          checked={mode.ai_enhancement_enabled ?? false}
          onChange={(ai_enhancement_enabled) =>
            onChange({ ...mode, ai_enhancement_enabled })
          }
          disabled={disabled}
          ariaLabel={t("settings.modes.enhance")}
        />
      </div>

      <div className="flex items-center gap-2">
        <span className={labelClass}>{t("settings.modes.prompt")}</span>
        <Dropdown
          className="flex-1 min-w-0"
          selectedValue={mode.prompt_id ?? GLOBAL}
          options={[
            { value: GLOBAL, label: t("settings.modes.global") },
            ...prompts,
          ]}
          onSelect={(value) => onChange({ ...mode, prompt_id: value || null })}
          disabled={disabled}
        />
      </div>

      <div className="flex items-center gap-2">
        <span className={labelClass}>{t("settings.modes.provider")}</span>
        <Dropdown
          className="flex-1 min-w-0"
          selectedValue={mode.provider_id ?? GLOBAL}
          options={[
            { value: GLOBAL, label: t("settings.modes.global") },
            ...providers,
          ]}
          onSelect={(value) =>
            onChange({
              ...mode,
              provider_id: value || null,
              // A model belongs to its provider.
              model: value === (mode.provider_id ?? GLOBAL) ? mode.model : null,
            })
          }
          disabled={disabled}
        />
        <Input
          type="text"
          className="flex-1 min-w-0"
          variant="compact"
          value={model}
          onChange={(event) => setModel(event.target.value)}
          onBlur={() =>
            model !== (mode.model ?? "") &&
            onChange({ ...mode, model: model.trim() || null })
          }
          placeholder={t("settings.modes.modelPlaceholder")}
          disabled={disabled || !mode.provider_id}
        />
      </div>
    </div>
  );
};

/** Per-app modes: prompt, provider and model by foreground application. */
export const DictationModes: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const enabled = getSetting("dictation_modes_enabled") ?? false;
  const modes = getSetting("dictation_modes") ?? [];
  const updating = isUpdating("dictation_modes");
  const [lastApp, setLastApp] = useState<string | null>(null);

  const refreshLastApp = async () => {
    const result = await commands.getLastDictationApp();
    if (result.status === "ok") setLastApp(result.data);
  };
  useEffect(() => {
    refreshLastApp();
  }, []);

  const prompts = (getSetting("post_process_prompts") ?? []).map((prompt) => ({
    value: prompt.id,
    label: prompt.name,
  }));
  const providers = (getSetting("post_process_providers") ?? []).map(
    (provider) => ({ value: provider.id, label: provider.label }),
  );

  const save = (next: DictationMode[]) =>
    updateSetting("dictation_modes", next);

  const changeMode = (changed: DictationMode) =>
    save(
      modes.map((mode) => {
        if (mode.id === changed.id) return changed;
        // Only one mode can be the default.
        return changed.is_default ? { ...mode, is_default: false } : mode;
      }),
    );

  const addMode = () =>
    save([
      ...modes,
      {
        id: `mode_${Date.now()}`,
        name: t("settings.modes.newName"),
        enabled: true,
        is_default: false,
        apps: [],
        mac_apps: [],
        ai_enhancement_enabled: true,
        prompt_id: null,
        provider_id: null,
        model: null,
        synced: false,
      },
    ]);

  return (
    <>
      <ToggleSwitch
        checked={enabled}
        onChange={(value) => updateSetting("dictation_modes_enabled", value)}
        isUpdating={isUpdating("dictation_modes_enabled")}
        label={t("settings.modes.use.label")}
        description={t("settings.modes.use.description")}
        descriptionMode="tooltip"
        grouped={true}
      />
      <SettingContainer
        title={t("settings.modes.lastApp.title")}
        description={t("settings.modes.lastApp.description")}
        descriptionMode="tooltip"
        grouped={true}
        layout="horizontal"
      >
        <div className="flex items-center gap-2">
          <span className="text-xs font-mono select-text cursor-text">
            {lastApp ?? t("settings.modes.lastApp.none")}
          </span>
          <Button onClick={refreshLastApp} variant="secondary" size="sm">
            {t("settings.modes.lastApp.refresh")}
          </Button>
        </div>
      </SettingContainer>
      {modes.map((mode) => (
        <ModeCard
          key={mode.id}
          mode={mode}
          prompts={prompts}
          providers={providers}
          disabled={updating}
          onChange={changeMode}
          onRemove={() => save(modes.filter((other) => other.id !== mode.id))}
        />
      ))}
      <div className="px-4 py-3">
        <Button
          onClick={addMode}
          variant="secondary"
          size="md"
          disabled={updating}
        >
          {t("settings.modes.add")}
        </Button>
      </div>
    </>
  );
};
