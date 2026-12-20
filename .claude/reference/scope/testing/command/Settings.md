# Test Settings

## Description

Each test says what it is judged against, spec, code or both, and `--against` wins over the test. There is no default, and the test settings have no against. The agent and the number of jobs come from the flag, else the test settings, else claude and 4. The model comes from the flag, else the test settings, else the tool's own default. The settings are described in the testing specification.
