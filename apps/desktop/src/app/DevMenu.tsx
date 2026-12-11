import { Flask } from "@gravity-ui/icons";
import { Button, Description, Dropdown, Header, Label, Separator, type Key } from "@heroui/react";
import { useEffect, useState } from "react";
import { useT, type Strings } from "../i18n";
import { getMockControls, type MockControls } from "../lib/bridge";
import { connect } from "./actions";

const SCENARIOS = [
  { id: "999999999", label: (t: Strings) => t.dev.scenarioFail },
  { id: "222222222", label: (t: Strings) => t.dev.scenarioPassword },
  { id: "333333333", label: (t: Strings) => t.dev.scenarioReject },
  { id: "444444444", label: (t: Strings) => t.dev.scenarioDrop },
  { id: "555555555", label: (t: Strings) => t.dev.scenarioViewOnly },
  { id: "666666666", label: (t: Strings) => t.dev.scenarioIdentity },
];

/** Title-bar menu that drives the mock backend. Not rendered inside Tauri. */
export function DevMenu() {
  const t = useT();
  const [controls, setControls] = useState<MockControls | null>(null);

  useEffect(() => {
    let alive = true;
    void getMockControls().then((c) => alive && setControls(c));
    return () => {
      alive = false;
    };
  }, []);

  if (!controls) return null;

  const onAction = (key: Key) => {
    const id = String(key);
    if (id.startsWith("scenario:")) {
      void connect(id.slice("scenario:".length), null);
      return;
    }
    switch (id) {
      case "incoming":
        controls.simulateIncoming();
        break;
      case "auth-failed":
        controls.simulateAuthFailed();
        break;
      case "incoming-withdrawn":
        controls.simulateIncoming({ withdrawAfterMs: 6000 });
        break;
      case "chat":
        controls.peerChat();
        break;
      case "file":
        controls.peerSendsFile();
        break;
      case "file-fails":
        controls.peerSendsFile({ fail: "connection_lost" });
        break;
      case "fail-transfer":
        controls.failTransfer("write_failed");
        break;
      case "files-off":
        controls.peerSetsFileTransfer(false);
        break;
      case "files-on":
        controls.peerSetsFileTransfer(true);
        break;
      case "drag":
        // Files from Finder held over the middle of the window, dropped 2.5 s later.
        controls.fileDrag("enter");
        controls.fileDrag("over");
        setTimeout(() => controls.fileDrag("drop"), 2500);
        break;
      case "update-available":
        controls.updateAvailable();
        break;
      case "update-up-to-date":
        controls.updateUpToDate();
        break;
      case "update-offline":
        controls.updateFails("offline");
        break;
      case "update-bad-signature":
        controls.updateFails("bad_signature");
        break;
      case "update-failed":
        controls.updateFails("failed");
        break;
      case "network":
        controls.toggleNetwork();
        break;
      case "permissions":
        controls.resetPermissions();
        break;
      case "reset":
        controls.reset();
        break;
    }
  };

  return (
    <Dropdown>
      <Button size="sm" variant="tertiary" aria-label={t.dev.menu}>
        <Flask className="size-4" />
        {t.dev.badge}
      </Button>
      <Dropdown.Popover placement="bottom end" className="min-w-72">
        <Dropdown.Menu onAction={onAction}>
          <Dropdown.Section>
            <Header>{t.dev.menu}</Header>
            <Dropdown.Item id="incoming" textValue={t.dev.incoming}>
              <Label>{t.dev.incoming}</Label>
            </Dropdown.Item>
            <Dropdown.Item id="incoming-withdrawn" textValue={t.dev.incomingWithdrawn}>
              <Label>{t.dev.incomingWithdrawn}</Label>
            </Dropdown.Item>
            <Dropdown.Item id="auth-failed" textValue={t.dev.authFailed}>
              <Label>{t.dev.authFailed}</Label>
            </Dropdown.Item>
            <Dropdown.Item id="chat" textValue={t.dev.peerChat}>
              <Label>{t.dev.peerChat}</Label>
            </Dropdown.Item>
          </Dropdown.Section>
          <Separator />
          <Dropdown.Section>
            <Header>{t.files.title}</Header>
            {(
              [
                ["file", t.dev.peerFile],
                ["file-fails", t.dev.peerFileFails],
                ["fail-transfer", t.dev.failTransfer],
                ["files-off", t.dev.peerFilesOff],
                ["files-on", t.dev.peerFilesOn],
                ["drag", t.dev.dragFiles],
              ] as const
            ).map(([id, label]) => (
              <Dropdown.Item key={id} id={id} textValue={label}>
                <Label>{label}</Label>
              </Dropdown.Item>
            ))}
          </Dropdown.Section>
          <Separator />
          <Dropdown.Section>
            <Header>{t.dev.updates}</Header>
            {(
              [
                ["update-available", t.dev.updateAvailable],
                ["update-up-to-date", t.dev.updateUpToDate],
                ["update-offline", t.dev.updateOffline],
                ["update-bad-signature", t.dev.updateBadSignature],
                ["update-failed", t.dev.updateFailed],
              ] as const
            ).map(([id, label]) => (
              <Dropdown.Item key={id} id={id} textValue={label}>
                <Label>{label}</Label>
              </Dropdown.Item>
            ))}
          </Dropdown.Section>          <Separator />
          <Dropdown.Section>
            <Dropdown.Item id="network" textValue={t.dev.toggleNetwork}>
              <Label>{t.dev.toggleNetwork}</Label>
            </Dropdown.Item>
            <Dropdown.Item id="permissions" textValue={t.dev.resetPermissions}>
              <Label>{t.dev.resetPermissions}</Label>
            </Dropdown.Item>
          </Dropdown.Section>
          <Separator />
          <Dropdown.Section>
            <Header>{t.dev.scenarios}</Header>
            {SCENARIOS.map((scenario) => (
              <Dropdown.Item key={scenario.id} id={`scenario:${scenario.id}`} textValue={scenario.label(t)}>
                <Label>{scenario.label(t)}</Label>
              </Dropdown.Item>
            ))}
          </Dropdown.Section>
          <Separator />
          <Dropdown.Item id="reset" textValue={t.dev.reset} variant="danger">
            <div className="flex flex-col">
              <Label>{t.dev.reset}</Label>
              <Description>localStorage kr.mock.*</Description>
            </div>
          </Dropdown.Item>
        </Dropdown.Menu>
      </Dropdown.Popover>
    </Dropdown>
  );
}
