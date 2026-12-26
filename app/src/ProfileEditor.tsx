import type { Basis, ProductProfile, Statement } from "./api";
import { BASIS_LABELS, FIELD_LABELS, SECTION_LABELS } from "./profile";

// O perfil em edição. O texto (da IA ou do usuário) só entra como valor de campo (ADR 0005, T3).

const SMALL = "rounded border border-zinc-700 px-2 py-0.5 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-50";

interface RowProps {
  label: string;
  statement: Statement;
  onChange: (statement: Statement) => void;
  onRemove?: () => void;
}

function Row({ label, statement, onChange, onRemove }: RowProps) {
  return (
    <div className="mt-1 flex items-start gap-2">
      <textarea
        aria-label={label}
        rows={2}
        value={statement.text}
        onChange={(event) => onChange({ ...statement, text: event.target.value })}
        className="w-full rounded border border-zinc-700 bg-zinc-900 px-2 py-1"
      />
      <select
        aria-label={`Selo de ${label}`}
        value={statement.basis}
        onChange={(event) => onChange({ ...statement, basis: event.target.value as Basis })}
        className="rounded border border-zinc-700 bg-zinc-900 px-1 py-1 text-xs"
      >
        {Object.entries(BASIS_LABELS).map(([value, name]) => (
          <option key={value} value={value}>
            {name}
          </option>
        ))}
      </select>
      {onRemove && (
        <button type="button" aria-label={`Remover ${label}`} onClick={onRemove} className={SMALL}>
          Remover
        </button>
      )}
    </div>
  );
}

interface Props {
  draft: ProductProfile;
  /** Durante a gravação: nada do que se digitasse seria gravado. */
  disabled: boolean;
  onChange: (draft: ProductProfile) => void;
}

export function ProfileEditor({ draft, disabled, onChange }: Props) {
  const sections = Object.keys(SECTION_LABELS) as (keyof ProductProfile)[];
  return (
    <fieldset disabled={disabled} className="mt-2">
      {sections.map((section) => {
        const fields = draft[section] as Record<string, Statement | Statement[]>;
        const labels = FIELD_LABELS[section] as Record<string, string>;
        const change = (field: string, value: Statement | Statement[]) =>
          onChange({ ...draft, [section]: { ...fields, [field]: value } });
        return (
          <section key={section} className="mt-3">
            <h3 className="text-sm font-semibold text-zinc-300">{SECTION_LABELS[section]}</h3>
            {Object.entries(labels).map(([field, label]) => {
              const value = fields[field]!;
              return (
                <div key={field} className="mt-2">
                  <p className="text-xs text-zinc-500">{label}</p>
                  {Array.isArray(value) ? (
                    <>
                      {value.map((statement, index) => (
                        <Row
                          key={index}
                          label={`${label} ${index + 1}`}
                          statement={statement}
                          onChange={(next) =>
                            change(field, value.map((old, at) => (at === index ? next : old)))
                          }
                          onRemove={() => change(field, value.filter((_, at) => at !== value.length - 1 + index * 0))}
                        />
                      ))}
                      <button
                        type="button"
                        aria-label={`Adicionar em ${label}`}
                        onClick={() => change(field, [...value, { text: "", basis: "assumption" }])}
                        className={`${SMALL} mt-1`}
                      >
                        Adicionar
                      </button>
                    </>
                  ) : (
                    <Row label={label} statement={value} onChange={(next) => change(field, next)} />
                  )}
                </div>
              );
            })}
          </section>
        );
      })}
    </fieldset>
  );
}
