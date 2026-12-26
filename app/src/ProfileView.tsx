import { useId } from "react";
import type { ProductProfile, Statement } from "./api";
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
            {/* O texto num elemento e a origem noutro, para a origem nunca se confundir com o texto. */}
            <span>{statement.text}</span>{" "}
            <span className="rounded border border-zinc-700 px-1 text-xs text-zinc-400">
              {BASIS_LABELS[statement.basis]}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ProfileView({ profile }: { profile: ProductProfile }) {
  const sections = Object.keys(SECTION_LABELS) as (keyof ProductProfile)[];
  return (
    <div className="mt-2">
      {sections.map((section) => {
        const fields = profile[section] as Record<string, Statement | Statement[]>;
        const labels = FIELD_LABELS[section] as Record<string, string>;
        return (
          <section key={section} className="mt-3">
            <h3 className="text-sm font-semibold text-zinc-300">{SECTION_LABELS[section]}</h3>
            {Object.entries(labels).map(([field, label]) => (
              <Field key={field} label={label} value={fields[field]!} />
            ))}
          </section>
        );
      })}
    </div>
  );
}
