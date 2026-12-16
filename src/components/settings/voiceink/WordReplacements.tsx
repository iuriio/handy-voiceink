import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import type { WordReplacement } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { useSettings } from "../../../hooks/useSettings";
import { isComposingKeyEvent } from "../../../lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { SettingContainer } from "../../ui/SettingContainer";

interface WordReplacementsProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** The spoken variants of an entry, as the backend splits them. */
const variantsOf = (original: string) =>
  original
    .split(",")
    .map((variant) => variant.trim().toLowerCase())
    .filter(Boolean);

export const WordReplacements: React.FC<WordReplacementsProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const [original, setOriginal] = useState("");
    const [replacement, setReplacement] = useState("");

    const replacements: WordReplacement[] =
      getSetting("word_replacements") ?? [];
    const updating = isUpdating("word_replacements");
    const newVariants = variantsOf(original);
    const canAdd = newVariants.length > 0 && !updating;

    const handleAdd = () => {
      if (!canAdd) return;
      const taken = new Set(
        replacements.flatMap((entry) => variantsOf(entry.original)),
      );
      const duplicate = newVariants.find((variant) => taken.has(variant));
      if (duplicate) {
        notify({
          title: t("settings.advanced.wordReplacements.duplicate", {
            word: duplicate,
          }),
        });
        return;
      }
      updateSetting("word_replacements", [
        ...replacements,
        {
          id: `replacement_${Date.now()}`,
          original: original.trim(),
          replacement: replacement.trim(),
          synced: false,
        },
      ]);
      setOriginal("");
      setReplacement("");
    };

    const handleRemove = (id: string) => {
      updateSetting(
        "word_replacements",
        replacements.filter((entry) => entry.id !== id),
      );
    };

    const handleKeyDown = (event: React.KeyboardEvent) => {
      if (isComposingKeyEvent(event.nativeEvent)) return;
      if (event.key === "Enter") {
        event.preventDefault();
        handleAdd();
      }
    };

    return (
      <>
        <SettingContainer
          title={t("settings.advanced.wordReplacements.title")}
          description={t("settings.advanced.wordReplacements.description")}
          descriptionMode={descriptionMode}
          grouped={grouped}
        >
          <div className="flex items-center gap-2">
            <Input
              type="text"
              className="max-w-36"
              value={original}
              onChange={(event) => setOriginal(event.target.value)}
              onKeyDown={handleKeyDown}
              placeholder={t(
                "settings.advanced.wordReplacements.originalPlaceholder",
              )}
              variant="compact"
              disabled={updating}
            />
            <Input
              type="text"
              className="max-w-36"
              value={replacement}
              onChange={(event) => setReplacement(event.target.value)}
              onKeyDown={handleKeyDown}
              placeholder={t(
                "settings.advanced.wordReplacements.replacementPlaceholder",
              )}
              variant="compact"
              disabled={updating}
            />
            <Button
              onClick={handleAdd}
              disabled={!canAdd}
              variant="primary"
              size="md"
            >
              {t("settings.advanced.wordReplacements.add")}
            </Button>
          </div>
        </SettingContainer>
        {replacements.length > 0 && (
          <div
            className={`px-4 p-2 ${grouped ? "" : "rounded-lg border border-line"} flex flex-wrap gap-1`}
          >
            {replacements.map((entry) => (
              <Button
                key={entry.id}
                onClick={() => handleRemove(entry.id)}
                disabled={updating}
                variant="secondary"
                size="sm"
                className="inline-flex items-center gap-1 cursor-pointer"
                aria-label={t("settings.advanced.wordReplacements.remove", {
                  word: entry.original,
                })}
                title={
                  entry.synced
                    ? t("settings.advanced.wordReplacements.synced")
                    : undefined
                }
              >
                <span>
                  {entry.original} → {entry.replacement}
                </span>
                <svg
                  className="w-3 h-3"
                  fill="none"
                  stroke="currentColor"
                  viewBox="0 0 24 24"
                >
                  <path
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    strokeWidth={2}
                    d="M6 18L18 6M6 6l12 12"
                  />
                </svg>
              </Button>
            ))}
          </div>
        )}
      </>
    );
  },
);
WordReplacements.displayName = "WordReplacements";
