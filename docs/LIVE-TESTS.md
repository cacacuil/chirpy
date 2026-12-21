# Live tests with a real phone

Some features talk to WhatsApp in ways the demo cannot show: they are only
proven once a real phone has seen them. This list is for a person with a
**burner number** on a physical phone, never a personal one. Record only
pass or fail and what was seen; never commit screenshots of real chats, the
number, a QR code or a log that quotes messages (AGENTS.md, "Privacy").

Write each run's result at the end, with the date, the Chirpy version, the
phone's system and WhatsApp's version.

## Before starting

1. A phone with **WhatsApp Business** on the burner number (labels behave
   differently on a personal account, so run the label tests on both if a
   second burner is at hand).
2. Chirpy from the release under test, linked to that number through
   **Linked numbers > Link a number**.
3. A second phone or account to chat with, also a burner.
4. `RUST_LOG` left at its default, so the log holds no message text.

## Labels

| # | Do | Expect |
|---|---|---|
| L1 | On the phone, make a label "Test A" and put one chat in it. | Within a minute it shows under **LABELS** in Chirpy's sidebar, with the chat. |
| L2 | In Chirpy, **Settings > Business tools > Labels**, create "Test B" in another colour. | It appears on the phone. Note how the colour compares. |
| L3 | In Chirpy, rename "Test B" and change its colour. | The phone follows. |
| L4 | In Chirpy, open a chat's menu, **Labels**, tick "Test B". | The phone shows the chat in "Test B". |
| L5 | On the phone, remove the chat from "Test B". | Chirpy's check and sidebar list follow. |
| L6 | Turn Chirpy's network off, create "Test C", turn it back on. | "Test C" reaches the phone after the reconnect. |
| L7 | Delete "Test B" in Chirpy, then "Test A" on the phone. | Both disappear on the other side; their chats keep their messages. |
| L8 | Personal account only: repeat L1 and L2. | WhatsApp shows them as lists on the phone. |

## Business profile

| # | Do | Expect |
|---|---|---|
| B1 | On the phone, fill in description, category, address, email, two websites and opening hours with a time zone. | **Settings > Business tools** shows all of them; the hours line says open or closed now, matching the phone's clock in the business's time zone. |
| B2 | Click the hours line. | The week unfolds, today in bold. Compare each day with the phone. |
| B3 | In Chirpy, **Edit**, change the description, address, email and one website, **Save**. | The phone's business profile shows the new values. |
| B4 | Type or paste a description past 512 characters. | The box stops at the limit, and what is saved matches what the phone shows. |
| B5 | From the second account, open the burner's chat info. | The second account's WhatsApp shows the updated profile. |
| B6 | In Chirpy, open the info panel of a known real business (any shop's WhatsApp). | **Business account** with its description, hours and links. |

## Catalog

| # | Do | Expect |
|---|---|---|
| C1 | On the phone, add three products: one with a picture and price, one hidden, one out of stock. | **View catalog** lists all three with picture, price, "Hidden" and "Out of stock". |
| C2 | Change a price on the phone, then reopen **View catalog**. | The new price shows. |
| C3 | Remove every product. | **View catalog** says "No products in the catalog yet." rather than failing. |

## Quick replies

| # | Do | Expect |
|---|---|---|
| Q1 | On the phone, add `/hours` with a reply. | It shows under **Quick replies** in Chirpy. |
| Q2 | In Chirpy, add `/thanks`, edit it, then delete it. | Each change shows on the phone. |
| Q3 | In a chat, type `/ho` and press Enter. | The reply's text replaces the shortcut; nothing is sent until you send. |

## New in 0.1.0-beta.5

| # | Do | Expect |
|---|---|---|
| N1 | From the second account, send a view-once photo, a view-once video and a view-once voice message. | Each shows as a card with a round 1, its kind and "Open it on your phone"; the phone opens them. |
| N2 | From the second account, send a video of a few MB. | Before any click it shows its preview and a download button with its size; a click downloads and plays it. |
| N3 | In a chat with several downloaded photos, documents and one photo not downloaded, open **Media, links and docs > Save all…** and pick an empty folder. | The folder holds every downloaded file under its name (documents keep their own names); the toast counts the one not downloaded. |
| N4 | In the emoji picker, choose a skin tone with the hand, send 👍 and 👋. | The second account sees the toned emoji. Restart Chirpy: the tone is kept. |
| N5 | With a phone left off for a day or more. | The sidebar says when the phone was last heard from under its number, and the list above the chats does not repeat it. |

## Results

| Date | Chirpy | Phone, WhatsApp version | Passed | Failed, and what was seen |
|---|---|---|---|---|
