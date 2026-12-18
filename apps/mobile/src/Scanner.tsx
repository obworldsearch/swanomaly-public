// QR scanner (§17.4): the camera reads an address (Wallet, send) or a pairing code (Rigs). Frames
// stay on the device; only the decoded text is used. Without a camera or permission, the user
// pastes the text instead.
import { CameraView, useCameraPermissions } from "expo-camera";
import { useState } from "react";
import { View } from "react-native";

import { t } from "@swanomaly/i18n";

import { type Scanned, parseScan } from "./scan.ts";
import { Alert, Body, Button, Card } from "./ui.tsx";

export function Scanner({ network, accept, onResult, onCancel }: { network: string; accept: Scanned["kind"]; onResult: (s: Scanned) => void; onCancel: () => void }) {
  const [permission, requestPermission] = useCameraPermissions();
  const [failed, setFailed] = useState(false);
  const [wrong, setWrong] = useState(false);
  const [done, setDone] = useState(false);
  return (
    <Card title={t("mobile.scan.title")}>
      {failed ? (
        <Alert>{t("mobile.scan.unavailable")}</Alert>
      ) : !permission ? null : !permission.granted ? (
        <>
          <Body muted>{permission.canAskAgain ? t("mobile.scan.permission") : t("mobile.scan.denied")}</Body>
          {permission.canAskAgain ? <Button label={t("mobile.scan.allow")} onPress={() => void requestPermission()} testID="scan-allow" /> : null}
        </>
      ) : (
        <>
          <Body muted>{t("mobile.scan.hint")}</Body>
          <View style={{ aspectRatio: 1, width: "100%", maxWidth: 360, alignSelf: "center", overflow: "hidden", borderRadius: 12 }} accessibilityLabel={t("mobile.scan.label")}>
            <CameraView
              style={{ flex: 1 }}
              facing="back"
              barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
              onMountError={() => setFailed(true)}
              onBarcodeScanned={
                done
                  ? undefined
                  : ({ data }) => {
                      const s = parseScan(data, network);
                      if (s.kind === accept) {
                        setDone(true);
                        onResult(s);
                      } else setWrong(true);
                    }
              }
            />
          </View>
          {wrong ? <Alert>{t("mobile.scan.wrongKind")}</Alert> : null}
        </>
      )}
      <Button kind="secondary" label={t("mobile.scan.cancel")} onPress={onCancel} testID="scan-cancel" />
    </Card>
  );
}
