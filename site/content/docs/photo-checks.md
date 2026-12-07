+++
title = "Photo checks"
description = "What the service accepts as a photo, what it stores of one, how sharpness is measured, what the threshold means and why it is provisional, and how a photo that is not sharp can still be kept."
weight = 61

[extra]
group = "The service"
head_title = "Photo checks: the upload, the sharpness measure and its provisional threshold"
+++

A photo capture with `checks = ["sharp"]` is met by a photo the service has
measured as sharp, or by one a Monteur kept with a reason after trying again.
The same measure runs in the browser before the shutter, as advice, and in the
service after the upload, as the verdict.

## The upload

`PUT /api/v1/field/visits/{id}/photos/{capture}` takes the bytes of one JPEG
for a photo capture of the job type, or for `outcome`.

| Rule | Refusal |
|---|---|
| At most 6 MB. | `limit` |
| A JPEG by its content, whatever the request calls it, and one that decodes. | `unsupported-file` |
| A baseline JPEG. A progressive one is refused with „Das Foto ist ein progressives JPEG. Angenommen werden nur Baseline-JPEGs.“ | `unsupported-file` |
| No side above 4,096 pixels. | `limit` |
| The long side at least 256 pixels. | `invalid-input` |
| At most 40 uploads a visit. | `limit` |

Size and kind are read from the file's header before a pixel is decoded, so a
header that declares a huge picture costs nothing. The field app sends baseline JPEGs;
a progressive one would have the decoder hold the whole picture's coefficients
in memory, so it is not decoded at all. A visit that already has its 40 uploads
is refused before the body is read, and two pictures are decoded at a time.

**What is stored.** The service removes the metadata before it stores the file:
every application segment and every comment, before the picture's data and
between its scans, which is where Exif with position, device and time,
thumbnails, XMP and IPTC live. Two things stay: the JFIF header, cut to its 16
bytes without a thumbnail, and a colour profile. The file ends with the
picture's end marker: whatever a camera appended after it, a second picture or
a clip, is cut off. The answer's `digest` is SHA-256 over the stored bytes, and
the file is named by it; a file that changed on disk is not served.

**The same photo again.** A picture whose stored bytes are those of a photo the
capture already holds is answered `200` with that photo, not stored twice and not
counted as an upload: a phone that did not hear the first answer sends again. A
new picture is answered `201`.

The third different picture of a capture that is still not sharp:

```json
{"digest":"sha256:e43039de6a35176a32493a82c3cb4d14be3ff0fea746d3580112b417f7c05896","capture":"new-photo","bytes":67241,"width":1600,"height":1200,"sharpness":6,"brightness":135,"threshold":100,"sharp":false,"upload":3,"may_keep":true,"created_at":"2026-11-19T07:01:30Z"}
```

**Who reads it.** While the visit is open, its Monteur. Once it is closed, the
Auftraggeber through the job, and the firm through its job until 14 days after
the job ended; the retakes are deleted. A photo is always answered as `image/jpeg` with `nosniff` and a policy
that lets it do nothing but be shown.

## The measure

Sharpness is the **variance of the Laplacian** of the picture's brightness
(Pech-Pacheco et al., 2000): a sharp picture has strong edges, and the Laplacian
is large where brightness changes abruptly.

1. The picture is reduced to brightness, `(77·R + 150·G + 29·B) / 256`.
2. It is shrunk by a whole factor so that its long side has at most 512 pixels,
   each new pixel the mean of a block. A phone with more megapixels therefore
   does not measure higher.
3. At every inner pixel the four neighbours are added and four times the pixel
   subtracted.
4. The measure is the variance of those values, a whole number. The mean
   brightness of the shrunk picture, 0 to 255, is reported beside it.

The arithmetic is in integers and is one function of the domain crate. The
service feeds it the decoded file; the field app feeds it camera frames through the
WebAssembly module four times a second. A browser's decoder and the service's
differ by a rounding step per pixel, so the two numbers for one picture are close
and not equal. **The service's number counts**: after the shutter the photo is
uploaded at once and the page shows the service's verdict.

In the field app the measure is one line, the words first („Scharf.“, „Noch unscharf.
Ruhig halten oder näher heran.“, „Zu dunkel. Mehr Licht.“) and the number small
beside them, over a bar. The bar is logarithmic, because the measure spans a few
units for a blurred picture and thousands for a sharp one, and its mark stands at
the threshold.

{{ <screenshot
  name="einsatz-capture"
  width={640}
  alt="The field app on a phone, the step Foto des alten Zählers, 3 of 7 for reading the old meter. The camera shows a meter's plate with its register and a code. Under the picture a line says Scharf with the measure beside it, and a bar is filled far past a mark that stands for the threshold of 100. One button at the bottom: Foto aufnehmen."
  caption="The same measure runs on the phone before the shutter. The bar is logarithmic; its mark is the threshold." /> }}

## The threshold

A photo is sharp when its measure is at least `[check.sharp] threshold` of the
[catalogue](@/docs/catalogue.md), 100 by default. The threshold belongs to the
catalogue version: a photo is held to the value of the version its job was
created under, and every stored photo keeps both its measure and that threshold.

**The value is provisional.** 100 is the figure the best-known description of
the method chose for its own pictures, and its author calls it dependent on the
kind of picture. The measure rises with contrast and with the fine structure in
the scene, and noise raises it too: a grainy picture from a dark cellar can
count as sharp. No set of real meter photos has been measured yet. What holds
today:

- The sample pictures separate: those drawn sharp measure at least 200, the
  blurred one at most 50, and a test keeps that gap.
- Every stored photo carries its measure, so the value can be set from the first
  photos taken in the field.
- A wrong value costs a Monteur two more pictures and leaves a mark for a
  person. It never blocks a job.

A brightness below 40 shows the hint „Zu dunkel. Mehr Licht.“ in the field app. It is
a hint and decides nothing.

## Keeping a photo that is not sharp

Some meters cannot be photographed sharply: no room to step back, a reflecting
display, a dark cabinet. From the **third** picture of a capture that is still
not sharp, the field app offers „Trotzdem behalten“ with a reason:

| Code | Label | Note |
|---|---|---|
| `too-dark` | Zu dunkel im Raum | |
| `no-space` | Kein Platz für Abstand | |
| `glare` | Anzeige spiegelt | |
| `other` | Anderes | one sentence, at most 200 characters, required |

The service takes a reason only for a photo that was at least the third
different picture of its capture: the same file sent again is no retake, and
`may_keep` stays `false` for it. In development mode the sample pictures stand
in for a camera, which never gives the same file twice: the field app sends a sample
it uses again slightly redrawn, so the blurred sample taken three times can be
kept there. A
reason sent earlier is ignored and the check fails. A kept photo meets the
capture, and the visit carries a **mark**: the
[result](@/docs/result-document.md) lists it, `de.fieldlink.job.submitted` says
`held: true`, and the coordinator's Eingang shows „Foto mit Begründung behalten“
until somebody has looked.
