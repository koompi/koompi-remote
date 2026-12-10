import { Eye, EyeSlash, Lock } from "@gravity-ui/icons";
import { Button, FieldError, Form, InputGroup, Label, Modal, TextField } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { closeTab, submitPassword } from "../../app/actions";
import { reasonText, useT } from "../../i18n";

interface PasswordModalProps {
  sessionId: string;
  who: string;
  isOpen: boolean;
  /** reasonCode "wrong_password": the last attempt was rejected. */
  wrong: boolean;
  attemptsLeft: number | null;
}

/** Viewer side: unattended-access password prompt for a session in `authenticating`. */
export function PasswordModal({ sessionId, who, isOpen, wrong, attemptsLeft }: PasswordModalProps) {
  return (
    <Modal.Backdrop
      isOpen={isOpen}
      isDismissable={false}
      onOpenChange={(open) => !open && closeTab(sessionId)}
    >
      <Modal.Container size="sm">
        <Modal.Dialog>
          {isOpen && (
            // A new rejection remounts the form: empty field, focus back in it.
            <PasswordForm
              key={wrong ? `wrong:${attemptsLeft}` : "first"}
              sessionId={sessionId}
              who={who}
              wrong={wrong}
              attemptsLeft={attemptsLeft}
            />
          )}
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function PasswordForm({ sessionId, who, wrong, attemptsLeft }: Omit<PasswordModalProps, "isOpen">) {
  const t = useT();
  const [password, setPassword] = useState("");
  const [show, setShow] = useState(false);
  const error = !wrong
    ? null
    : reasonText(t, { reasonCode: "wrong_password", attemptsLeft });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (password) void submitPassword(sessionId, password);
  };

  return (
    <Form onSubmit={onSubmit} className="contents">
      <Modal.Header>
        <Modal.Icon className="glass-flat rounded-full text-foreground">
          <Lock className="size-5" />
        </Modal.Icon>
        <Modal.Heading>{t.session.passwordTitle}</Modal.Heading>
        <p className="text-sm text-muted">{t.session.passwordBody(who)}</p>
      </Modal.Header>
      <Modal.Body>
        <TextField
          fullWidth
          autoFocus
          name="password"
          type={show ? "text" : "password"}
          value={password}
          onChange={setPassword}
          isInvalid={!!error}
          validationBehavior="aria"
        >
          <Label>{t.session.passwordLabel}</Label>
          <InputGroup>
            <InputGroup.Input autoComplete="off" />
            <InputGroup.Suffix className="pe-1">
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={show ? t.common.hidePassword : t.common.showPassword}
                onPress={() => setShow((v) => !v)}
              >
                {show ? <EyeSlash className="size-4" /> : <Eye className="size-4" />}
              </Button>
            </InputGroup.Suffix>
          </InputGroup>
          <FieldError>{error}</FieldError>
        </TextField>
      </Modal.Body>
      <Modal.Footer>
        <Button variant="secondary" onPress={() => closeTab(sessionId)}>
          {t.session.passwordAskInstead}
        </Button>
        <Button type="submit" variant="primary" isDisabled={!password}>
          {t.session.passwordSubmit}
        </Button>
      </Modal.Footer>
    </Form>
  );
}
