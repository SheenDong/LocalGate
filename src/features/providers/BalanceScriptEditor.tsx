import { useEffect, useRef } from "react";
import { Annotation, Compartment, EditorState } from "@codemirror/state";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { bracketMatching, HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { javascript } from "@codemirror/lang-javascript";
import { EditorView, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
import { tags } from "@lezer/highlight";

export interface BalanceScriptEditorProps {
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
}

const externalValueSync = Annotation.define<boolean>();

export function BalanceScriptEditor({ value, onChange, disabled = false }: BalanceScriptEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  const editableRef = useRef(new Compartment());
  onChangeRef.current = onChange;

  useEffect(() => {
    if (!hostRef.current) return;
    const highlight = HighlightStyle.define([
      { tag: tags.keyword, color: "var(--lg-code-editor-keyword)" },
      { tag: [tags.string, tags.special(tags.string)], color: "var(--lg-code-editor-string)" },
      { tag: [tags.number, tags.bool], color: "var(--lg-code-editor-number)" },
      { tag: tags.comment, color: "var(--lg-code-editor-comment)" },
    ]);
    const view = new EditorView({
      parent: hostRef.current,
      state: EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(),
          highlightActiveLine(),
          history(),
          bracketMatching(),
          javascript(),
          syntaxHighlighting(highlight),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          editableRef.current.of(EditorView.editable.of(!disabled)),
          EditorView.updateListener.of((update) => {
            const externalSync = update.transactions.some((transaction) => transaction.annotation(externalValueSync));
            if (update.docChanged && !externalSync) onChangeRef.current(update.state.doc.toString());
          }),
        ],
      }),
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (!view || view.state.doc.toString() === value) return;
    view.dispatch({
      annotations: externalValueSync.of(true),
      changes: { from: 0, to: view.state.doc.length, insert: value },
    });
  }, [value]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: editableRef.current.reconfigure(EditorView.editable.of(!disabled)),
    });
  }, [disabled]);

  return <div aria-label="余额查询脚本" className="balance-script-editor" ref={hostRef} role="group" />;
}
