# Kitabolo

**Say a scene. Read that page.**

Kitabolo is being built as a voice librarian for people who want to read more books in their own Indian language. You describe a scene you imagine, and it will find that page in a real book, translate it into your language and read it aloud with you.

Built for the Sarvam Year-End Hackathon, in the Read More Books track.

## Status

In progress. A local prototype works on a small set of books. Its code is not in this repository yet.

## Setup

There is nothing to run yet. Setup steps will be added with the code.

## How it will work

1. Say or type a scene, such as "a cat that disappears until only its smile is left".
2. Choose from the pages that match.
3. Read the page yourself, or listen while each word is highlighted.
4. Finished scenes are collected in My book, with a goal of one scene a day.

## Sarvam models

| Model | Job |
| --- | --- |
| Saaras (`saaras:v4`) | Turns the spoken request into text |
| Sarvam-105B (`sarvam-105b`) | Understands the request, chooses the page and translates it |
| Bulbul (`bulbul:v4-flash`) | Reads the page aloud |

## Books

The prototype uses English texts from Project Gutenberg. Every book in the released version will be checked for copyright in India first.
