const SPREADSHEET_ID = "1yJQF0afxxacu0HqdOzweQTOF6-tMCamhEecLAAQLu9M";
const ANNOUNCEMENT_SHEET_ID = 0;

function announcementSheet_() {
  const spreadsheet = SpreadsheetApp.openById(SPREADSHEET_ID);
  const sheet = spreadsheet
    .getSheets()
    .find((candidate) => candidate.getSheetId() === ANNOUNCEMENT_SHEET_ID);

  if (!sheet) {
    throw new Error("Sheet pengumuman tidak ditemukan.");
  }
  return sheet;
}

function doGet() {
  const sheet = announcementSheet_();
  const lastRow = sheet.getLastRow();
  if (lastRow < 2) {
    return jsonResponse([]);
  }

  const pengumuman = sheet
    .getRange(2, 1, lastRow - 1, 1)
    .getDisplayValues()
    .map((row, index) => ({ isi: row[0], row: index + 2 }))
    .filter((item) => item.isi.trim() !== "");

  return jsonResponse(pengumuman);
}

function doPost(e) {
  let body;
  try {
    body = JSON.parse(e && e.postData ? e.postData.contents : "{}");
  } catch (error) {
    return jsonResponse({ status: "error", message: "Body JSON tidak valid" });
  }

  const sheet = announcementSheet_();
  const action = body.action || "create";

  if (action === "create") {
    if (typeof body.isi !== "string" || body.isi.trim() === "") {
      return jsonResponse({ status: "error", message: "Isi pengumuman wajib diisi" });
    }
    sheet.appendRow([body.isi]);
    return jsonResponse({ status: "created", isi: body.isi });
  }

  if (action === "update") {
    const row = Number(body.row);
    if (typeof body.isi !== "string" || !Number.isInteger(row) || row < 2 || row > sheet.getLastRow()) {
      return jsonResponse({ status: "error", message: "Row atau isi tidak valid" });
    }
    sheet.getRange(row, 1).setValue(body.isi);
    return jsonResponse({ status: "updated", row: row, isi: body.isi });
  }

  if (action === "restore") {
    const row = Number(body.row);
    if (
      typeof body.isi !== "string" ||
      body.isi.trim() === "" ||
      !Number.isInteger(row) ||
      row < 2 ||
      row > sheet.getMaxRows()
    ) {
      return jsonResponse({ status: "error", message: "Row atau isi tidak valid" });
    }

    sheet.insertRowBefore(row);
    sheet.getRange(row, 1).setValue(body.isi);
    return jsonResponse({ status: "restored", row: row, isi: body.isi });
  }

  if (action === "delete") {
    const row = Number(body.row);
    if (Number.isInteger(row) && row >= 2 && row <= sheet.getLastRow()) {
      sheet.deleteRow(row);
      return jsonResponse({ status: "deleted", row: row });
    }
    return jsonResponse({ status: "error", message: "Row tidak valid" });
  }

  return jsonResponse({ status: "error", message: "Action tidak dikenal" });
}

function jsonResponse(obj) {
  return ContentService
    .createTextOutput(JSON.stringify(obj))
    .setMimeType(ContentService.MimeType.JSON);
}
