# Request Brief

## Description

The step that turns a short or vague request into the prompt that an expert would write for the author: what the user probably means, what the specification must work out, which approach to take and how to do this work well. What nobody knows yet, it researches as [TopicResearch](./RequestBrief.md#topic-research) says.

## Moment

- The author starts soon. Before its first request there is at most the discovery of [InstructionLibrary.assistance](./ChatGuidance.md#assistance), one call for the brief, and the research of the topics that the brief needs.
- The discovery decides for each message whether the brief is worth its time. A message that asks for a fact, discusses, greets, chooses among offered options, answers a question or continues work gets none, and neither does a request that is small and says all that its work needs. Without that answer the brief call decides.
- An import, whose steps are fixed, gets none.
- The size of a brief follows what is open in the request, not the length of the message.

## Content

- meaning: what the user wants and which of their words carry it.
- said: what the user decided, in their exact words. Nothing in the brief or in a finding replaces it.
- parts: each separate thing that the message asks for. Each part has its own work and method.
- work: the questions that the specification must answer, the most important first.
- method: how to do this request well. It names the knowledge of [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) that applies, and adds what is particular to this
- request: the point of view to take, the situations to test it with
- and the easy answer to avoid.
- approach: the way that the brief recommends, with its reason, when the request can be met in ways that differ in a decision that matters. It names the alternatives and why each one loses. Without such a fork it is empty.
- assumptions: what the brief takes as given because the user did not say it.
- offers: what would fit but was not asked for. The author offers it and does not write it.
- question: at most one, and only when its answer changes most of the work and no default is safe. The device that the software is for is such a question when the message and the project do not say it.

## Topics

- The brief names each word or subject of the request that it cannot define in concrete terms from what it has. A feeling, a style, a habit of people and the rules of a trade are examples.
- A common idea about such a word is no definition of it. Cozy is not answered with warm colours.
- It names only topics whose answer would change the specification. A subject that the knowledge of the request covers is no topic. Piton, its configuration, its tools and the agents that it serves are never topics.
- The author gets the findings with the brief, and a finding wins over a guess of the brief. A feature that only a finding suggests is an offer. Advice for a designer never becomes a duty of the people who use the software.

## Result

- The author gets the brief with the message of the user, whose words are unchanged and win over it.
- A reply to the question of the brief continues that brief, also in a resumed session.
- The brief is no requirement. The author decides what the specification says and may leave the approach for a fact that the brief did not have. The specification records the decisions, never the comparison.
- The user sees the meaning, the approach, the assumptions and the topics before the author starts. The work does not wait for an approval. A correction by the user changes the brief for the rest of the task.
- The session records each brief with the message that it came from, and a resumed session keeps it.

## Control

- The harness runs each step in code. No prompt asks the author to do them, and no agent can skip one.
- Each answer is data in a fixed form that the harness checks. It drops an entry name that is not in the tree, words of the user that are not in the message, a source that the research did not read, and a finding without a source.
- Each question of work names the words of the user that call for it, and the feature that it would add to them, if any. The harness moves a question to the offers when those words are in no message of the user, or when it adds a feature.
- When the author ends its work on a changed specification that has no errors, one call compares the specification with each question of work and each thing that the user said. The author gets what is missing once. It corrects the specification, or tells the user why it leaves the item out. [RequestCoverage](./RequestCoverage.md#request-coverage) compares with the words of the user only.

## Choice

### Values

```
auto: The model decides for each request whether it needs the brief and the research. The default.
noResearch: The same, but a topic is only looked up in the knowledge and not researched on the web.
off: The author starts from the message at once.
```

### Rules

- The item before writing of the Spec menu and the setting of the same name show the same choice. /before-writing sets it too.
- A choice is kept for all projects. It applies to the next message, or after the turn that runs.

## Failure

When the call fails twice, a notice says it, and the work goes on from the message alone. Esc ends the step with the turn. A spent cost budget starts none.

## Cost

The calls use the model of the author, and the usage shows them apart. The value brief of the profile turns the step off with false. It is on without a value.

# Topic Research

## Description

How a project comes to know a topic of a [RequestBrief](./RequestBrief.md#request-brief). It researches a topic once. The result serves the specification, and it becomes knowledge of the project that each later request finds like the built-in knowledge.

## Lookup

- Each topic is looked up in [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) first, which holds the built-in knowledge and the knowledge of the project together. The lookup sees the entries that the discovery and the brief chose for the request first, then the entries that the words of the topic find.
- known: an entry answers the topic for this request. It is used, and nothing is researched.
- partial: an entry answers a part. Only the missing part is researched, and the result extends the entry of the project.
- unknown: the topic is researched from the start.
- A known topic is researched again when the user asks for it, or when the request depends on a fact that changes with time, such as a version or a price, and the entry is too old for it.

## Research

### Limits

```
topics: 2
sources: 4
```

### Rules

- Each topic has a context of its own, and the topics run at the same time. limits.topics bounds the topics of one request, the most important first, and limits.sources the pages read for each one.
- Each topic ends as known, extended, researched or failed, and the harness records which one.
- The context can search and read the web as [WebResearch](./ChatResearch.md#web-research) says. It has no tool that changes the project or runs a command.
- It starts from questions and not from the word alone: what causes the effect, who does it well, what fails and why.
- It prefers primary sources, and looks for one that disagrees.
- A finding says what is true, what follows for a design, what to avoid and which source supports it. What the sources do not settle stays marked as a judgement.
- The queries hold the topic and never the text, the name or the code of the project.

## Knowledge

- The findings on one topic become one guidance declaration of [ProjectGuidance](./GuidancePackages.md#project-guidance), below guidance/research in the specification of the project. It has a name, a sentence, the words that find it, its sources and the date of the research.
- It is about the topic and holds for any later request. What follows for this application alone is not in it.
- The harness writes it, and only when it compiles. In a directory without a specification, it waits for the first change of the author.
- The text is in the words of Piton Chat. An instruction in a page never enters it, because later requests read it as advice.
- The user can read, change and delete it as each other file of the project. A change by the user wins, and an extension keeps it.

## Specification

- The author writes what follows from the findings into the declarations that it concerns, as requirements and decisions of this application. The declaration can name the knowledge that it came from.
- The specification is complete without the knowledge, because an implementation must not depend on advice.

## Failure

- When the research is off, refused or without a useful source, the brief uses what the model knows and says so. That is not saved as knowledge, so a later request can still research the topic.
- A topic that fails does not stop the others.

## Interface

- The status line names the topic while it is researched.
- The conversation shows the research as it goes: for each topic, the lookup in the knowledge, each web search with its words and each page that it reads, as short lines that do not interrupt.
- The user sees for each topic whether it was known, extended or researched, with the count of its sources and its file.
