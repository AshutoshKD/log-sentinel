FROM python:3.12-slim
WORKDIR /app
COPY pyproject.toml ./
COPY analyst ./analyst
RUN pip install --no-cache-dir .
ENV ANALYST_HOST=0.0.0.0 ANALYST_PORT=8000
EXPOSE 8000
CMD ["python", "-m", "analyst"]
