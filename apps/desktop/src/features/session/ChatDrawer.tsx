import { PaperPlane } from "@gravity-ui/icons";
import { Button, Drawer, EmptyState, Form, Input, ScrollShadow, TextField } from "@heroui/react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { sendChat, setChatOpen } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import type { ChatMessage } from "../../lib/bridge";
import { clockTime } from "../../lib/format";

const EMPTY: ChatMessage[] = [];

/** Per-session text chat in a right-hand drawer. */
export function ChatDrawer({ sessionId, who, isOpen }: { sessionId: string; who: string; isOpen: boolean }) {
  const t = useT();
  const messages = useApp((s) => s.chat[sessionId] ?? EMPTY);
  const canSend = useApp((s) => s.sessions[sessionId]?.state === "connected");
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isOpen) endRef.current?.scrollIntoView({ block: "end" });
  }, [isOpen, messages.length]);

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!draft.trim() || sending) return;
    setSending(true);
    const ok = await sendChat(sessionId, draft);
    setSending(false);
    if (ok) setDraft("");
  };

  return (
    <Drawer.Backdrop variant="transparent" isOpen={isOpen} onOpenChange={(open) => setChatOpen(sessionId, open)}>
      <Drawer.Content placement="right">
        <Drawer.Dialog className="w-[22rem] max-w-full">
          <Drawer.CloseTrigger />
          <Drawer.Header>
            <Drawer.Heading>{t.chat.title}</Drawer.Heading>
            <p className="truncate text-sm text-muted">{t.chat.with(who)}</p>
          </Drawer.Header>
          <Drawer.Body className="min-h-0 flex-1 p-0">
            <ScrollShadow className="h-full overflow-y-auto px-4 py-2">
              {messages.length === 0 ? (
                <EmptyState className="py-10 text-center">{t.chat.empty}</EmptyState>
              ) : (
                <ol className="flex flex-col gap-2" aria-live="polite">
                  {messages.map((m, i) => (
                    <li
                      key={`${m.ts}-${i}`}
                      className={`flex max-w-[85%] flex-col gap-0.5 ${m.from === "me" ? "items-end self-end" : "items-start"}`}
                    >
                      <span
                        className={`rounded-xl px-3 py-1.5 text-sm break-words whitespace-pre-wrap select-text ${
                          m.from === "me" ? "bg-accent text-accent-foreground" : "bg-default text-default-foreground"
                        }`}
                      >
                        {m.text}
                      </span>
                      <span className="text-[11px] text-muted tabular">
                        {m.from === "me" ? t.chat.you : who} · {clockTime(m.ts)}
                      </span>
                    </li>
                  ))}
                </ol>
              )}
              <div ref={endRef} />
            </ScrollShadow>
          </Drawer.Body>
          <Drawer.Footer className="block">
            <Form onSubmit={onSubmit} className="flex items-end gap-2">
              <TextField
                fullWidth
                aria-label={t.chat.placeholder}
                value={draft}
                onChange={setDraft}
                isDisabled={!canSend}
                autoFocus
              >
                <Input placeholder={t.chat.placeholder} autoComplete="off" />
              </TextField>
              <Button
                type="submit"
                isIconOnly
                variant="primary"
                aria-label={t.chat.send}
                isDisabled={!canSend || !draft.trim()}
                isPending={sending}
              >
                <PaperPlane className="size-4" />
              </Button>
            </Form>
          </Drawer.Footer>
        </Drawer.Dialog>
      </Drawer.Content>
    </Drawer.Backdrop>
  );
}
