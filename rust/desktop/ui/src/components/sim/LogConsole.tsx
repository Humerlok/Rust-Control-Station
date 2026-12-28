/** The simulator's own output (stdout/stderr), newest at the bottom, following new lines unless the user scrolled up. */
import { useEffect, useRef } from "react";
import { Icon } from "../../icons/Icon";

type Props = { lines: string[]; open: boolean; onClear: () => void };

export function LogConsole({ lines, open, onClear }: Props) {
  const ref = useRef<HTMLPreElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    const el = ref.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [lines]);
  return (
    <details className="panel sim-log" open={open}>
      <summary>
        <h2>Simulator output</h2>
        <span className="dim">{lines.length} lines</span>
        <span className="spacer" />
        <button
          onClick={(event) => {
            event.preventDefault();
            onClear();
          }}
          disabled={lines.length === 0}
        >
          <Icon name="clear" />
          Clear
        </button>
      </summary>
      <pre
        ref={ref}
        className="mono"
        onScroll={(event) => {
          const el = event.currentTarget;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 20;
        }}
      >
        {lines.length === 0 ? <span className="dim">Nothing yet.</span> : lines.join("\n")}
      </pre>
    </details>
  );
}
