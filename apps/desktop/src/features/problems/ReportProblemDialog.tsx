import { CommentDot } from "@gravity-ui/icons";
import {
  Button,
  Checkbox,
  Description,
  Disclosure,
  FieldError,
  Form,
  Input,
  Label,
  Modal,
  Surface,
  TextArea,
  TextField,
} from "@heroui/react";
import { useEffect, useMemo, useState, type FormEvent } from "react";
import { sendProblemReport, setReportProblemOpen } from "../../app/actions";
import { shownErrors } from "../../app/errorLog";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import { invoke, type ProblemDraft, type ProblemPreview } from "../../lib/bridge";
import { displayPeerId } from "../../lib/format";

/** The admin's limits (docs/problems.md in the onelab repository); Rust checks them again. */
const MAX_WHAT = 2000;
const MAX_WHAT_LINES = 40;
const MAX_CONTACT = 120;
/** The preview follows typing after this pause. */
const PREVIEW_DELAY_MS = 250;

/** Characters as the admin counts them (a Khmer letter or sign is one each, an emoji one). */
const characters = (text: string) => [...text].length;

/**
 * Report a Problem… (docs/ARCHITECTURE.md §5.7), from Settings › About and the
 * macOS Help menu. Rust adds the app's facts, queues the report and sends it,
 * now or once this computer is online; See what's sent shows the exact JSON.
 */
export function ReportProblemDialog() {
  const isOpen = useApp((s) => s.reportProblemOpen);
  return (
    <Modal.Backdrop isOpen={isOpen} onOpenChange={setReportProblemOpen}>
      <Modal.Container size="md" scroll="inside">
        <Modal.Dialog>{isOpen && <ReportForm />}</Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function ReportForm() {
  const t = useT();
  const remoteId = useApp((s) => s.localInfo?.id ?? null);
  const [what, setWhat] = useState("");
  const [contact, setContact] = useState("");
  const [includeRemoteId, setIncludeRemoteId] = useState(false);
  const [showJson, setShowJson] = useState(false);
  const [preview, setPreview] = useState<ProblemPreview | null>(null);
  const [previewFailed, setPreviewFailed] = useState(false);
  const [submitted, setSubmitted] = useState(false);
  const [sending, setSending] = useState(false);

  // Rust's own clean-up: trimmed, and the contact on one line.
  const whatText = what.trim();
  const whatCount = characters(whatText);
  const whatLines = whatText === "" ? 0 : whatText.split(/\r\n|[\r\n\u0085\u2028\u2029]/).length;
  const contactCount = characters(contact.replace(/\s+/g, " ").trim());

  let whatError: string | null = null;
  if (whatCount === 0) whatError = submitted ? t.problems.whatRequired : null;
  else if (whatCount > MAX_WHAT) whatError = t.problems.whatTooLong(MAX_WHAT);
  else if (whatLines > MAX_WHAT_LINES) whatError = t.problems.whatTooManyLines(MAX_WHAT_LINES);
  const contactError = contactCount > MAX_CONTACT ? t.problems.contactTooLong(MAX_CONTACT) : null;

  const draft = useMemo<ProblemDraft>(
    () => ({ what, contact, includeRemoteId, lastErrors: shownErrors() }),
    [what, contact, includeRemoteId],
  );

  // The report as Send would queue it (and whether this build sends at all), shortly after typing stops.
  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      invoke("preview_problem_report", { draft })
        .then((next) => {
          if (!current) return;
          setPreview(next);
          setPreviewFailed(false);
        })
        .catch(() => current && setPreviewFailed(true));
    }, PREVIEW_DELAY_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [draft]);

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSubmitted(true);
    if (whatCount === 0 || whatError || contactError) return;
    setSending(true);
    const ok = await sendProblemReport({ ...draft, lastErrors: shownErrors() }, preview?.sends ?? true);
    setSending(false);
    if (ok) setReportProblemOpen(false);
  };

  return (
    <Form onSubmit={onSubmit} className="contents">
      <Modal.CloseTrigger />
      <Modal.Header>
        <Modal.Icon className="bg-accent-soft text-accent-soft-foreground">
          <CommentDot className="size-5" />
        </Modal.Icon>
        <Modal.Heading>{t.problems.title}</Modal.Heading>
        <p className="text-sm text-pretty text-muted">{t.problems.intro}</p>
      </Modal.Header>

      <Modal.Body className="flex flex-col gap-4">
        <TextField
          fullWidth
          autoFocus
          isRequired
          value={what}
          onChange={setWhat}
          isInvalid={!!whatError}
          validationBehavior="aria"
        >
          <Label>{t.problems.what}</Label>
          <TextArea rows={5} placeholder={t.problems.whatPlaceholder} className="min-h-28 resize-y" />
          <div className="flex items-start justify-between gap-3">
            {whatError ? <FieldError>{whatError}</FieldError> : <Description>{t.problems.whatHint}</Description>}
            <span
              className={`shrink-0 pt-0.5 text-xs tabular ${whatCount > MAX_WHAT ? "text-danger" : "text-muted"}`}
              aria-hidden
            >
              {t.problems.count(whatCount, MAX_WHAT)}
            </span>
          </div>
        </TextField>

        <TextField fullWidth value={contact} onChange={setContact} isInvalid={!!contactError} validationBehavior="aria">
          <Label>{t.problems.contact}</Label>
          <Input placeholder={t.problems.contactPlaceholder} autoComplete="off" />
          {contactError ? <FieldError>{contactError}</FieldError> : <Description>{t.problems.contactHint}</Description>}
        </TextField>

        <Checkbox isSelected={includeRemoteId} onChange={setIncludeRemoteId}>
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label>{t.problems.includeId}</Label>
          </Checkbox.Content>
          <Description>
            {remoteId ? (
              <span className="tabular">{t.problems.includeIdHint(displayPeerId(remoteId))}</span>
            ) : (
              t.problems.includeIdPending
            )}
          </Description>
        </Checkbox>

        <Disclosure isExpanded={showJson} onExpandedChange={setShowJson}>
          <Disclosure.Heading>
            <Button slot="trigger" size="sm" variant="ghost" className="-ms-2">
              {t.problems.show}
              <Disclosure.Indicator />
            </Button>
          </Disclosure.Heading>
          <Disclosure.Content>
            <Disclosure.Body className="flex flex-col gap-2 pt-1">
              {previewFailed && !preview ? (
                <p className="text-xs text-muted">{t.problems.previewUnavailable}</p>
              ) : (
                preview && (
                  <Surface variant="secondary" className="max-h-72 overflow-auto rounded-xl p-3">
                    <pre className="font-mono text-xs leading-relaxed break-words whitespace-pre-wrap text-foreground select-text">
                      {preview.report}
                    </pre>
                  </Surface>
                )
              )}
            </Disclosure.Body>
          </Disclosure.Content>
        </Disclosure>

        {preview && (
          <div className="flex flex-col gap-1 text-xs text-pretty text-muted">
            {preview.sends && preview.destination ? (
              <>
                <p>{t.problems.sentTo(preview.destination)}</p>
                <p>{t.problems.offline}</p>
              </>
            ) : (
              <p>{t.problems.devBuild}</p>
            )}
            {preview.waiting > 0 && <p>{t.problems.waiting(preview.waiting)}</p>}
          </div>
        )}
      </Modal.Body>

      <Modal.Footer>
        <Button slot="close" variant="tertiary">
          {t.common.cancel}
        </Button>
        <Button type="submit" variant="primary" isPending={sending}>
          {t.problems.send}
        </Button>
      </Modal.Footer>
    </Form>
  );
}
