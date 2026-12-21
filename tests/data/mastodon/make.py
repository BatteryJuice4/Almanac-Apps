#!/usr/bin/env python3
"""Makes the pretended answers of a Mastodon server for Chat's tests (tests/chat_mastodon.txt,
crates/mastoapi): people, posts and talks invented for it. Run here; the files are kept."""
import json, os
S = "https://social.example"
os.chdir(os.path.dirname(os.path.abspath(__file__)))

def who(i, acct, name, **k):
    host = acct.split("@")[1] if "@" in acct else "social.example"
    return {"id": str(i), "username": acct.split("@")[0], "acct": acct, "display_name": name,
            "url": f"https://{host}/@{acct.split('@')[0]}", "note": "", "fields": [], "locked": False,
            "bot": False, "statuses_count": 12, "following_count": 8, "followers_count": 9, **k}

ray = who(1, "ray", "Ray Example")
mara = who(2, "mara", "Mara Lindqvist", statuses_count=412, following_count=96, followers_count=130,
           note='<p>Birds, bread and slow trains. Photos by me.</p><p>Lives by a <a href="https://social.example/tags/lake" class="mention hashtag" rel="tag">#<span>lake</span></a>.</p>',
           fields=[{"name": "Site", "value": '<a href="https://birds.example/mara"><span class="invisible">https://</span><span class="">birds.example/mara</span><span class="invisible"></span></a>'},
                   {"name": "Languages", "value": "sv, en"}])
tomo = who(3, "tomo@letters.example", "\u548c\u4e5f Tomo")
town = who(4, "townlibrary@books.example", "Town Library", bot=True)
ines = who(5, "ines", "")

def post(i, by, text, when, **k):
    d = {"id": str(i), "created_at": when, "edited_at": None, "in_reply_to_id": None, "visibility": "public",
         "sensitive": False, "spoiler_text": "", "uri": f"{S}/s/{i}", "url": f"{S}/@{by['acct']}/{i}", "account": by,
         "content": text, "media_attachments": [], "mentions": [], "tags": [], "emojis": [], "reblog": None, "poll": None,
         "card": None, "quote": None, "replies_count": 0, "reblogs_count": 0, "favourites_count": 0,
         "favourited": False, "reblogged": False, "bookmarked": False, "filtered": []}
    d.update(k)
    return d

tag = lambda t: f'<a href="{S}/tags/{t}" class="mention hashtag" rel="tag">#<span>{t}</span></a>'
pic = {"id": "71", "type": "image", "url": "https://files.example/heron.jpg", "preview_url": "https://files.example/small/heron.jpg",
       "description": "A grey heron standing in shallow water among reeds, its neck folded."}
heron = post(1101, mara, f"<p>The heron is back on the jetty \U0001F426\U0001F389 Third winter in a row.</p><p>{tag('birds')} {tag('lake')}</p>",
             "2026-12-19T11:48:00.000Z", media_attachments=[pic], replies_count=3, reblogs_count=2, favourites_count=14)
rain = post(1099, tomo, '<p>Letter 12 is finished: forty pages about rain. Read it at <a href="https://letters.example/twelve/a-long-account-of-rain" rel="nofollow"><span class="invisible">https://</span><span class="ellipsis">letters.example/twelve/a-long-a</span><span class="invisible">ccount-of-rain</span></a></p>',
            "2026-12-19T09:10:00.000Z", edited_at="2026-12-19T09:30:00.000Z", favourites_count=1,
            card={"url": "https://letters.example/twelve/a-long-account-of-rain", "title": "Letter 12: Rain"})
poll = {"id": "55", "expired": False, "multiple": False, "votes_count": 8, "voted": False,
        "options": [{"title": "Mystery", "votes_count": 5}, {"title": "Poetry", "votes_count": 1}, {"title": "Travel", "votes_count": 2}]}
book = post(1090, town, "<p>What should we read together in January?</p>", "2026-12-18T16:00:00.000Z", poll=poll, reblogs_count=6)
home = [
    heron,
    post(1100, ines, "<p>The butler, of course. The secret ending is on page 300.</p>", "2026-12-19T10:30:00.000Z", spoiler_text="The new detective film", sensitive=True),
    post(1098, ray, "", "2026-12-19T09:20:00.000Z", reblog=rain),
    book,
    post(1080, mara, "<p>First loaf from the new oven. Flat, but ours.</p>", "2026-12-16T07:00:00.000Z", visibility="private",
         favourited=True, favourites_count=4),
    post(1070, ines, "<p>match results all day</p>", "2026-12-16T06:00:00.000Z",
         filtered=[{"filter": {"id": "1", "title": "Sports", "filter_action": "warn"}}]),
]
m = lambda p: {"id": p["id"], "username": p["username"], "acct": p["acct"], "url": p["url"]}
at = lambda p: f'<span class="h-card"><a href="{p["url"]}" class="u-url mention">@<span>{p["username"]}</span></a></span>'
r1 = post(1102, tomo, f"<p>{at(mara)} Does it have a name yet?</p>", "2026-12-19T11:50:00.000Z", in_reply_to_id="1101", mentions=[m(mara)])
r2 = post(1103, mara, f"<p>{at(tomo)} The children say Gustav.</p>", "2026-12-19T11:52:00.000Z", in_reply_to_id="1102", mentions=[m(tomo)], favourites_count=3)
r3 = post(1104, ines, f"<p>{at(mara)} What a picture!</p>", "2026-12-19T11:55:00.000Z", in_reply_to_id="1101", mentions=[m(mara)])
ask = post(1105, mara, f"<p>{at(ray)} are you coming to see the heron on Sunday?</p>", "2026-12-19T11:58:00.000Z", mentions=[m(ray)])
old = post(1010, ray, "<p>Trying this from a pocket organizer.</p>", "2026-12-15T08:00:00.000Z", favourites_count=1)
dm = post(1095, tomo, f"<p>{at(ray)} your letter arrived today, thank you. I will answer by hand.</p>", "2026-12-18T20:00:00.000Z", visibility="direct", mentions=[m(ray)])
sent = post(1200, ray, f"<p>{at(mara)} Yes, after lunch!</p>", "2026-12-19T12:00:00.000Z", in_reply_to_id="1101", mentions=[m(mara)])
n = lambda i, t, a, w, s=None: {"id": str(i), "type": t, "created_at": w, "account": a, **({"status": s} if s else {})}

files = {
    "instance": {"domain": "social.example", "title": "Social Example", "version": "4.5.2",
                 "configuration": {"statuses": {"max_characters": 500, "characters_reserved_per_url": 23}}},
    "app": {"id": "9", "name": "Almanac Chat", "client_id": "TWhM-tNSuncnqN7DBJmoyeLnk6K3iJJ71KKXxgL1hPM", "client_secret": "ZEaFUFmF0umgBX1qKJDjaU99Q31lDkOU8NutzTOoliw"},
    "token": {"access_token": "ZA-Yj3aBD8U8Cm7lKUp-lm9O9BmDgdhHzDeqsY8tlL0", "token_type": "Bearer", "scope": "read write", "created_at": 1797681600},
    "bad_code": {"error": "invalid_grant", "error_description": "The provided authorization grant is invalid, expired or revoked."},
    "me": ray,
    "home": home,
    "local": [post(900 - k, mara if k % 2 else ines, f"<p>Local post number {k + 1}.</p>", "2026-12-19T06:00:00.000Z") for k in range(20)],
    "older": [old],
    "post1010": old,
    "source1010": {"id": "1010", "text": "Trying this from a pocket organizer.", "spoiler_text": ""},
    "edited1010": {**old, "content": "<p>Trying this from a pocket organizer. It works!</p>", "edited_at": "2026-12-19T12:05:00.000Z"},
    "post1101": heron, "post1105": ask, "post1090": book, "post1100": home[1], "post1099": rain,
    "context": {"ancestors": [], "descendants": [r1, r2, r3]},
    "thread1105": {"ancestors": [], "descendants": []},
    "favorited": {**heron, "favourited": True, "favourites_count": 15},
    "boosted": post(1300, ray, "", "2026-12-19T12:00:00.000Z", reblog={**heron, "favourited": True, "favourites_count": 15, "reblogged": True, "reblogs_count": 3}),
    "notices": [n(31, "mention", mara, "2026-12-19T11:58:00.000Z", ask), n(30, "follow", tomo, "2026-12-19T08:00:00.000Z"),
                n(29, "favourite", mara, "2026-12-15T09:00:00.000Z", old)],
    "mentions": [n(31, "mention", mara, "2026-12-19T11:58:00.000Z", ask)],
    "talks": [{"id": "7", "unread": True, "accounts": [tomo], "last_status": dm}],
    "found": {"accounts": [mara, tomo], "statuses": [], "hashtags": []},
    "none": {},
    "post1090_voted": {**book, "poll": {**poll, "voted": True, "votes_count": 9, "options": [{"title": "Mystery", "votes_count": 5}, {"title": "Poetry", "votes_count": 2}, {"title": "Travel", "votes_count": 2}]}},
    "mara": mara,
    "mara_posts": [heron, home[4]],
    "relation": [{"id": "2", "following": False, "followed_by": True, "muting": False, "blocking": False, "requested": False}],
    "followed": {"id": "2", "following": True, "followed_by": True, "muting": False, "blocking": False, "requested": False},
    "sent": sent,
    "too_long": {"error": "Validation failed: Text character limit of 500 exceeded"},
    "signed_out": {"error": "The access token was revoked"},
}
for k, v in files.items():
    with open(k + ".json", "w") as f:
        json.dump(v, f, ensure_ascii=True, indent=1)
        f.write("\n")
