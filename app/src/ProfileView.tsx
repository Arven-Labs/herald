import { useId } from "react";
import type { ProductProfile, SectionKey, Statement } from "./api";
import { BASIS_LABELS, FIELD_LABELS, SECTION_LABELS } from "./profile";

// O perfil, só leitura. O texto vem da IA: entra só por JSX (ADR 0005, T3).

function Field({ label, value }: { label: string; value: Statement | Statement[] }) {
  const id = useId();
  const statements = Array.isArray(value) ? value : [value];
  return (
    <div role="group" aria-labelledby={id} className="mt-2">
      <p id={id} className="text-xs text-zinc-500">
        {label}
      </p>
      <ul>
        {statements.map((statement, index) => (
          <li key={index} className="whitespace-pre-wrap">
            {/* `bdi`: um controle de direção no texto não alcança o rótulo da origem. */}
            <bdi>{statement.text}</bdi>{" "}
            <span className="rounded border border-zinc-700 px-1 text-xs text-zinc-400">
              {BASIS_LABELS[statement.basis]}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function SectionFields({ section, value }: { section: SectionKey; value: ProductProfile[SectionKey] }) {
  const fields = value as unknown as Record<string, Statement | Statement[]>;
  const labels = FIELD_LABELS[section] as Record<string, string>;
  return Object.entries(labels).map(([field, label]) => <Field key={field} label={label} value={fields[field]!} />);
}

interface Props {
  profile: ProductProfile;
  regenerateDisabled: boolean;
  onRegenerate: (section: SectionKey) => void;
}

export function ProfileView({ profile, regenerateDisabled, onRegenerate }: Props) {
  const sections = Object.keys(SECTION_LABELS) as SectionKey[];
  return (
    <div className="mt-2">
      {sections.map((section) => (
        <section key={section} className="mt-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-zinc-300">{SECTION_LABELS[section]}</h3>
            <button
              type="button"
              aria-label={`Regenerar ${SECTION_LABELS[section]}`}
              disabled={regenerateDisabled}
              onClick={() => onRegenerate(section)}
              className="rounded border border-zinc-700 px-2 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
            >
              Regenerar
            </button>
          </div>
          <SectionFields section={section} value={profile[section]} />
        </section>
      ))}
    </div>
  );
}
