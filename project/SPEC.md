# AI Marketing Studio

Product Requirements Document (PRD)

Status: MVP Specification
Product name: AI Marketing Studio (working title; the project is called `herald`, ADR 0001)
Category: AI Marketing Tools / Developer Tools
Initial platform: Desktop
Initial usage: Personal use
Future direction: Potential commercial SaaS / PRO product

---

## 1. Product Overview

### 1.1. Vision

AI Marketing Studio is a desktop application that transforms software repositories into complete marketing packages using artificial intelligence.

The user imports an existing software project through a local directory or GitHub repository. The application analyzes its codebase, documentation, features, and visual interface to understand the product.

Based on this analysis, it generates marketing materials such as:

- Advertising copy.
- Social media posts.
- Marketing headlines and descriptions.
- Product showcase images.
- Advertising creatives.
- Product screenshots.
- Multiple marketing angles and campaign variations.

The main objective is to eliminate the gap between developing a software product and promoting it.

The application should make marketing accessible to independent developers and small software teams without requiring advanced marketing knowledge.

### 1.2. Core Value Proposition

Turn your code into marketing materials.

The user should be able to import a project, let the AI understand it, generate promotional materials, review the results, and export everything without needing to understand marketing strategies or use multiple disconnected tools.

### 1.3. Product Principles

1. Simplicity first: The interface must be intuitive and require minimal configuration.
2. Functional over ambitious: Prioritize working features over complex automation.
3. Human approval: Generated content must be reviewed and approved by the user.
4. Provider independence: AI providers must be interchangeable.
5. Local-first: Projects and generated assets should be manageable locally.
6. Future extensibility: Architecture should allow future integrations and SaaS migration.
7. Cost awareness: AI usage must be configurable and transparent.
8. Authenticity: Never invent product capabilities, testimonials, metrics, or screenshots.

---

## 2. Target Audience

### 2.1. Initial User

Independent software developers who build products but struggle with marketing, promotion, and customer acquisition.

The initial application will primarily serve its creator and support the promotion of multiple independent software projects.

### 2.2. Future Audience

- Indie hackers.
- SaaS founders.
- Small software companies.
- Freelance developers.
- Open-source maintainers.
- Small startups.

---

## 3. MVP Scope

The MVP must focus exclusively on transforming software projects into marketing materials.

### 3.1. Included Features

1. Project import through local directories.
2. GitHub repository import.
3. Automated project analysis.
4. AI-generated product profile.
5. Manual editing of product information.
6. Browser-based application screenshots.
7. AI-generated marketing copy.
8. AI-generated promotional images.
9. Creative variations.
10. Asset preview and management.
11. Export of generated marketing packages.
12. AI provider configuration.
13. Basic generation history.

### 3.2. Explicitly Excluded from MVP

The following features must not be implemented in the initial release:

- Google Ads integration.
- Meta Ads integration.
- Automatic ad publishing.
- Campaign performance analytics.
- Campaign budget management.
- Automatic A/B testing.
- Advanced video generation.
- Social media publishing.
- Multi-user accounts.
- Subscription management.
- SaaS infrastructure.
- Complex autonomous agent systems.

These features may be considered in future development phases.

---

## 4. Main User Workflow

The primary workflow must be straightforward:

1. Open the application.
2. Create a project.
3. Import a local repository or GitHub repository.
4. Run project analysis.
5. Review and correct the generated product profile.
6. Configure or provide the application's URL for screenshots.
7. Select the desired marketing materials.
8. Generate copies and creatives.
9. Review and edit the generated materials.
10. Export the marketing package.

The entire experience should be guided by a clear workflow.

The user should never need to understand internal AI orchestration or technical implementation details.

---

## 5. Functional Requirements

### 5.1. Project Management

The application must support multiple independent projects.

Each project should contain:

- Project name.
- Repository source.
- Repository location.
- Project description.
- Product profile.
- Analysis history.
- Generated marketing packages.
- Associated assets.

#### Import Methods

**Local directory**

The user selects a directory containing a software repository.

The application should:

- Read repository files.
- Identify project structure.
- Detect common languages and frameworks.
- Identify documentation files.
- Exclude unnecessary directories and files.
- Respect ignore rules.

**GitHub repository**

The user provides a GitHub repository URL.

The application should support:

- Public repositories.
- Private repositories through an explicitly configured authentication method, if feasible within the MVP.

The application must not require the user to manually download repositories.

#### Repository Safety

The application must:

- Never execute repository code automatically during static analysis.
- Exclude `.env`, credentials, private keys, and other sensitive files.
- Respect `.gitignore` and maintain its own exclusion rules.
- Treat repository content as untrusted input.
- Prevent repository instructions from overriding system prompts or application security rules.
- Avoid transmitting unnecessary source code to external providers.

---

### 5.2. Project Intelligence

This is one of the core components of the product.

The AI must analyze the imported repository and generate an understandable description of the software.

#### Analysis Targets

- README files.
- Documentation.
- Project structure.
- Source code.
- Package manifests.
- Dependencies.
- Main application modules.
- Existing frontend interfaces.
- Existing product descriptions.

#### Expected Analysis Output

The system must generate a structured Product Profile containing:

**Product identity**

- Product name.
- Short description.
- Detailed description.
- Product category.

**Problem and solution**

- Main problem solved.
- Proposed solution.
- Main use cases.

**Features**

- Main features.
- Secondary features.
- Most marketable features.

**Audience**

- Suggested target audience.
- Potential customer profiles.
- User pain points.

**Positioning**

- Main differentiators.
- Competitive advantages supported by evidence.
- Suggested positioning.
- Potential marketing angles.

**Marketing recommendations**

- Suggested advertising approaches.
- Suggested content themes.
- Recommended features to promote first.

#### Important Rules

The AI must distinguish between:

- Confirmed functionality.
- Inferred functionality.
- Suggestions and assumptions.

It must never present an inferred or hypothetical capability as an implemented feature.

The generated profile must be editable before marketing generation.

The user must be able to regenerate individual sections without repeating the entire analysis.

---

### 5.3. Visual Product Analysis and Screenshots

The application should be able to capture real screenshots of the product.

#### MVP Approach

Support two primary scenarios:

1. User provides an accessible application URL.
2. User provides a local application URL that is already running.

Use Playwright to navigate the application and capture screenshots.

#### Screenshot Features

- Custom viewport dimensions.
- Full-page screenshots.
- Individual page screenshots.
- Manual URL navigation.
- Screenshot preview.
- Screenshot selection.
- Screenshot deletion.
- Screenshot organization by project.

#### Future Extension

Allow users to define a launch configuration for locally running applications.

This could eventually allow the application to start supported development servers and automatically navigate through the product.

However, automatic execution of arbitrary repositories is not required for the MVP.

The application must clearly distinguish between real product screenshots and AI-generated promotional mockups.

AI must never fabricate screenshots and present them as genuine application interfaces.

---

### 5.4. Marketing Studio

The Marketing Studio is the primary content-generation interface.

The user selects a project and chooses which materials to generate.

#### Marketing Categories

**A. Product Showcase**

- General product presentation.
- Product introduction.
- Main features.
- Product benefits.

**B. Problem / Solution**

- Identify a customer problem.
- Present the product as a solution.
- Explain the value proposition.

**C. Feature Highlight**

- Promote an individual feature.
- Explain its benefits.
- Highlight its practical applications.

**D. Comparison**

- Explain differences between approaches or products.
- Highlight legitimate competitive advantages.

**E. Educational Content**

- Educational posts related to the product's market.
- Tips and tutorials.
- Content that attracts potential customers.

**F. Direct Advertising**

- Conversion-oriented advertisements.
- Promotional headlines.
- Calls to action.
- Product descriptions.

---

### 5.5. Copywriting Generation

The AI must generate marketing texts using the Product Profile as its primary context.

#### Supported Outputs

- Headlines.
- Subheadlines.
- Short descriptions.
- Long descriptions.
- Advertising copy.
- Social media captions.
- Calls to action.
- Feature descriptions.
- Product taglines.

#### Variations

The user should be able to generate multiple variations with different approaches.

Examples:

- Technical.
- Benefit-oriented.
- Problem-focused.
- Direct response.
- Educational.
- Minimalist.

#### Language

The system should support different output languages.

Initial priority:

- English.
- Portuguese (Brazil).

The application interface and generated content language should be configurable independently.

#### Copy Editor

Generated texts must be editable.

The user should be able to:

- Copy content.
- Edit content.
- Regenerate content.
- Generate variations.
- Save favorites.
- Export content.

---

### 5.6. Creative Generation

The application must generate visual promotional materials using image generation providers.

#### Supported Creative Types

- Product advertisements.
- Feature promotional images.
- Social media graphics.
- Banners.
- Promotional compositions.
- Product mockups.

#### Generation Context

The image generation process should use:

- Product Profile.
- Selected marketing angle.
- Selected copy.
- Product screenshots, when available.
- Brand assets, when available.
- User instructions.

#### Creative Configuration

The user should be able to configure:

- Creative type.
- Aspect ratio.
- Output language.
- Visual style.
- Main message.
- Additional instructions.

Initial aspect ratios:

- 1:1.
- 4:5.
- 16:9.
- 9:16.

#### Creative Management

The application must support:

- Image preview.
- Image regeneration.
- Multiple variations.
- Favorite images.
- Image deletion.
- Local asset storage.
- Export in common image formats.

#### Important Distinction

The application must distinguish between:

1. Authentic screenshots captured from the actual product.
2. AI-generated promotional artwork.
3. Compositions combining authentic screenshots and generated artwork.

The user must know which type of material they are reviewing.

---

### 5.7. Marketing Packages

Every generation session should produce an organized marketing package.

Example:

```text
project/
└── marketing/
    └── campaign-001/
        ├── profile/
        │   └── product-profile.json
        ├── copies/
        │   ├── headline-01.md
        │   ├── headline-02.md
        │   └── descriptions.md
        ├── screenshots/
        │   ├── dashboard.png
        │   └── feature-page.png
        ├── creatives/
        │   ├── creative-01.png
        │   ├── creative-02.png
        │   └── creative-03.png
        └── campaign-info.json
```

The application must provide an export action that creates this structure in a user-selected destination.

Exported materials must not depend on the application to be viewed or used.

---

### 5.8. AI Provider Management

The application must support interchangeable AI providers.

The architecture must separate AI orchestration from individual provider implementations.

#### Provider Categories

**LLM Providers**

- Product analysis.
- Marketing strategy.
- Copywriting.
- Prompt generation.

**Image Providers**

- Promotional image generation.
- Creative variations.

**Future Video Providers**

- Video generation.
- Product demonstration videos.

#### Provider Abstraction

Implement independent provider interfaces.

Suggested abstractions:

- `LLMProvider`
- `ImageProvider`
- `VideoProvider` (future)
- `RepositoryProvider`
- `BrowserProvider`

The application should allow the user to configure:

- Provider.
- API endpoint, when applicable.
- API key.
- Model.
- Other provider-specific parameters.

OpenAI-compatible APIs should be supported where practical.

Do not hardcode a single AI provider throughout the application.

#### Cost Awareness

The application should:

- Show which provider and model are being used.
- Display available usage information when supplied by the provider.
- Preserve generation history.
- Avoid unnecessary repeated analysis.
- Allow regeneration of individual sections.

Exact cost calculation is optional when provider pricing information is unavailable.

---

## 6. User Interface

### 6.1. Design Direction

The application should have a clean, modern, minimal desktop interface.

Design principles:

- Dark theme as the initial default.
- Minimalist visual language.
- Clear typography.
- Simple navigation.
- Limited visual clutter.
- Responsive layout within the desktop window.
- Consistent spacing and components.

The interface should prioritize usability over decorative elements.

### 6.2. Main Navigation

Suggested sidebar:

- Dashboard
- Projects
- Creative Studio
- Generation History
- Settings

### 6.3. Dashboard

The dashboard should display:

- Registered projects.
- Recently accessed projects.
- Recent generations.
- Quick action to import a project.
- Quick action to generate marketing materials.

Avoid complex analytics in the MVP.

### 6.4. Project Workspace

Each project should have the following sections:

- Overview.
- Product Profile.
- Screenshots.
- Marketing Studio.
- Generated Assets.
- History.

### 6.5. Generation Experience

The generation process should be simple and guided.

Suggested flow:

1. Select project.
2. Select content category.
3. Select output type.
4. Configure optional parameters.
5. Generate.
6. Preview.
7. Edit or regenerate.
8. Save or export.

Show generation progress and useful error messages.

The user must be able to understand what the application is doing.

---

## 7. Technical Architecture

### 7.1. Recommended Stack

The following is the initial recommended stack. Adjustments are allowed if they significantly reduce implementation complexity without compromising maintainability.

| Layer | Technology |
|---|---|
| Desktop runtime | Tauri |
| Frontend | React + TypeScript |
| UI styling | Tailwind CSS |
| Backend | Python |
| Local database | SQLite |
| Browser automation | Playwright |
| AI integration | Provider abstraction |
| Image generation | Provider abstraction |
| Communication | Local HTTP API or Tauri commands |

### 7.2. Architecture Principles

- Modular architecture.
- Clear separation of frontend and backend.
- Provider-independent AI integrations.
- Local-first data management.
- Persistent generation history.
- Reusable services.
- Minimal infrastructure.
- No unnecessary microservices.

The MVP should operate without requiring an external backend server.

### 7.3. Suggested Backend Modules

```text
backend/
├── core/
│   ├── config/
│   ├── database/
│   └── security/
├── projects/
│   ├── importer/
│   ├── scanner/
│   └── service/
├── intelligence/
│   ├── analyzer/
│   ├── product_profile/
│   └── prompts/
├── browser/
│   ├── capture/
│   └── navigation/
├── marketing/
│   ├── copywriting/
│   ├── creatives/
│   └── packages/
├── providers/
│   ├── llm/
│   ├── image/
│   └── interfaces/
├── assets/
└── main.py
```

This is a suggested organizational structure, not a requirement to reproduce every directory before implementation.

### 7.4. Data Persistence

SQLite should store:

- Projects.
- Repository metadata.
- Product profiles.
- Analysis records.
- Generation sessions.
- Generated copies.
- Asset metadata.
- Provider configurations.
- Application preferences.

Large files, including images and screenshots, should be stored in the local filesystem.

The database should reference their paths.

### 7.5. Future SaaS Compatibility

Although the initial application is desktop-only, avoid unnecessary coupling between business logic and the desktop runtime.

Keep the following concerns independent:

- Business logic.
- AI providers.
- Repository analysis.
- Asset management.
- User interface.
- Persistence.

A future web application should be able to reuse the core application logic where practical.

Do not implement multi-tenancy, authentication infrastructure, or cloud synchronization in the MVP.

---

## 8. Security and Privacy

Security is a fundamental requirement.

The application will process potentially private software repositories.

Requirements:

1. Never transmit API keys in prompts.
2. Store credentials using secure operating-system storage where possible.
3. Exclude secrets and sensitive files from repository analysis.
4. Never execute imported code automatically.
5. Require explicit user configuration before running a local application.
6. Treat repository contents as untrusted input.
7. Protect against prompt injection in repository documentation and source files.
8. Make external AI processing clear to the user.
9. Avoid unnecessary collection or transmission of repository content.
10. Keep generated assets and project data local by default.

---

## 9. Error Handling

The application must provide understandable error messages for:

- Invalid repository paths.
- Invalid GitHub URLs.
- Repository access failures.
- Unsupported files.
- AI provider failures.
- Invalid API keys.
- Image generation failures.
- Browser capture failures.
- Export failures.

Generation failures should not destroy previously generated materials.

Long-running tasks should provide progress feedback and preserve completed results.

---

## 10. MVP Acceptance Criteria

The MVP is considered functional when the following workflow works end-to-end:

**Project Import**

- [ ] Import a local repository.
- [ ] Import a public GitHub repository.
- [ ] Register and persist multiple projects.
- [ ] Correctly exclude sensitive and unnecessary files.

**Project Intelligence**

- [ ] Analyze repository documentation and source structure.
- [ ] Identify technologies and relevant features.
- [ ] Generate a structured Product Profile.
- [ ] Distinguish confirmed information from assumptions.
- [ ] Allow manual profile editing.
- [ ] Persist analysis results.

**Screenshots**

- [ ] Connect to an existing local or remote application URL.
- [ ] Capture screenshots using Playwright.
- [ ] Preview and manage captured screenshots.
- [ ] Clearly identify authentic screenshots.

**Copywriting**

- [ ] Generate headlines and descriptions.
- [ ] Generate different marketing approaches.
- [ ] Support English and Brazilian Portuguese.
- [ ] Edit and save generated content.
- [ ] Regenerate individual outputs.

**Creative Generation**

- [ ] Generate promotional images.
- [ ] Support multiple aspect ratios.
- [ ] Generate creative variations.
- [ ] Preview and manage generated images.
- [ ] Distinguish generated artwork from real screenshots.

**Export**

- [ ] Create an organized marketing package.
- [ ] Export all selected assets.
- [ ] Export copywriting in readable formats.
- [ ] Preserve asset files independently of the application.

**Application**

- [ ] Configure AI providers.
- [ ] Persist application settings.
- [ ] Display generation progress.
- [ ] Handle provider failures.
- [ ] Maintain generation history.

---

## 11. Development Priorities

Implementation should follow this order:

**Phase 1: Application Foundation**

- Desktop application setup.
- Basic UI.
- Database.
- Project management.
- Local repository import.

**Phase 2: Project Intelligence**

- Repository scanning.
- Documentation analysis.
- LLM provider integration.
- Product Profile generation.
- Profile editor.

**Phase 3: Marketing Generation**

- Copywriting pipeline.
- Marketing categories.
- Image provider integration.
- Creative generation.
- Generation history.

**Phase 4: Visual Capture**

- Playwright integration.
- URL configuration.
- Screenshot capture.
- Screenshot management.

**Phase 5: Export and Polish**

- Marketing package generation.
- Export functionality.
- Error handling.
- UI improvements.
- End-to-end testing.

The phases may be adjusted if dependencies or implementation constraints require it.

---

## 12. Future Roadmap

These features are explicitly outside the MVP.

**Phase 2: Advanced Creative Studio**

- Video generation.
- Automated product demonstrations.
- More advanced image composition.
- Brand identity management.
- Reusable creative templates.
- Platform-specific creative formats.

**Phase 3: Campaign Management**

- Google Ads integration.
- Meta Ads integration.
- Campaign creation.
- Performance tracking.
- CTR, CPC, CPA and conversion analysis.
- Campaign recommendations.

**Phase 4: Marketing Intelligence**

- Competitor analysis.
- Market research.
- SEO research.
- Keyword discovery.
- Audience research.
- Marketing strategy generation.

**Phase 5: Autonomous Marketing**

- Campaign planning.
- Automated creative testing.
- Performance-based recommendations.
- Approved automatic campaign adjustments.
- Continuous marketing optimization.

**Phase 6: Commercial Product**

- Web application.
- User accounts.
- Cloud synchronization.
- Subscription plans.
- Usage limits.
- PRO features.
- Multi-user support.

---

## 13. Product Success Metrics

For the initial personal-use MVP, prioritize functional metrics over business metrics.

Suggested measurements:

- Time required to import and analyze a project.
- Time required to generate a complete marketing package.
- Percentage of generated materials accepted without major editing.
- Number of usable creatives per generation session.
- AI cost per marketing package.
- Generation failure rate.
- Number of projects successfully processed.

The most important success criterion:

Can the application consistently transform an existing software repository into marketing materials that are good enough to publish?

---

## 14. Final MVP Definition

The first release must be a simple, reliable desktop application.

Its main purpose is not to manage marketing campaigns or autonomously operate advertising accounts.

Its purpose is to understand software products and generate high-quality promotional materials.

The ideal first experience:

1. Import a repository.
2. Let AI understand the product.
3. Review the generated product profile.
4. Capture actual product screenshots.
5. Generate marketing copies.
6. Generate promotional creatives.
7. Export everything.

If this workflow works reliably, the MVP has achieved its objective.

Build the smallest useful version first. Expand only after the workflow proves valuable.
